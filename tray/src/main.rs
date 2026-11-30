//! Tandem's tray app: a flyout by the clock to switch accounts, and a settings window.
#![windows_subsystem = "windows"]

use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tandem::config::{self, Profile};
use tandem::identity::{self, Identity};
use tandem::signin::{self, Outcome, Progress, SignIn};
use tandem::{accounts, claude, launch, paths, taskbar};
use tauri::menu::{Menu, MenuBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::window::{Effect, EffectsBuilder};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    WindowEvent, Wry,
};
use tauri_plugin_autostart::ManagerExt;

const FLYOUT_WIDTH: f64 = 376.0;
const TRAY_ID: &str = "tandem";

struct Shared {
    /// Where the tray icon is (physical x, y, width, height), from its last click.
    tray_rect: Mutex<Option<(f64, f64, f64, f64)>>,
    /// When the flyout last hid itself because it lost focus.
    hidden_at: Mutex<Option<Instant>>,
    /// The flyout's content height, as its page measured it.
    flyout_height: Mutex<f64>,
    /// The account being signed in, and the flag that stops waiting for it.
    signin: Mutex<Option<(String, Arc<AtomicBool>)>>,
}

type Res<T> = Result<T, String>;

/// Run slow work (process scans, file and shell calls) off the UI thread.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> anyhow::Result<T> + Send + 'static) -> Res<T> {
    match tauri::async_runtime::spawn_blocking(f).await {
        Ok(r) => r.map_err(|e| format!("{e:#}")),
        Err(e) => Err(e.to_string()),
    }
}

fn changed(app: &AppHandle) {
    let _ = app.emit("accounts-changed", ());
    refresh_tray_menu(app);
}

// ------------------------------------------------------------------ accounts as the pages see them

#[derive(Serialize, Clone)]
struct AccountView {
    id: String,
    /// The account's name in Tandem ("Default" for Claude's own window).
    name: String,
    /// What to show as its title: its name, or for the default window, who is signed in.
    title: String,
    color: String,
    hex: String,
    main: bool,
    /// Its window is on screen.
    open: bool,
    /// Its Claude is running, perhaps only in the tray.
    running: bool,
    /// "in", "out" or "unknown"
    signin: &'static str,
    since: Option<String>,
    /// Who is signed in, as Claude recorded it.
    email: Option<String>,
    plan: Option<String>,
    org: Option<String>,
    shortcuts: bool,
    /// Pinned to the taskbar.
    pinned: bool,
    /// Its avatar's letters.
    initials: String,
    folder: String,
    /// Lives in Tandem's own folder (false for adopted folders, which can be moved in).
    managed: bool,
    /// Waiting to be named after whoever signs in.
    auto_name: bool,
}

fn hex(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

fn who(id: Option<Identity>) -> (Option<String>, Option<String>, Option<String>) {
    match id {
        Some(i) => {
            let org = i.is_organization().then(|| i.organization_name.clone()).flatten();
            (Some(i.email_address.clone()), i.plan(), org)
        }
        None => (None, None, None),
    }
}

fn view(p: &Profile) -> AccountView {
    let s = accounts::status(p);
    let (email, plan, org) = who(identity::for_profile(p));
    AccountView {
        id: p.id.clone(),
        name: p.name.clone(),
        title: p.name.clone(),
        color: p.color.clone(),
        hex: hex(config::color_rgb(&p.color).unwrap_or([150, 150, 150])),
        main: false,
        open: s.open,
        running: s.running,
        signin: match s.signin {
            SignIn::SignedIn => "in",
            SignIn::SignedOut => "out",
            // No log to go by (new, or logs cleared): if Claude recorded who signed in, they did.
            SignIn::Unknown if email.is_some() => "in",
            SignIn::Unknown => "unknown",
        },
        since: s.since,
        email,
        plan,
        org,
        shortcuts: !accounts::existing_shortcuts(p).is_empty(),
        pinned: accounts::pinned_shortcut(p).is_some(),
        initials: identity::initials(&p.name),
        folder: p.data_dir.display().to_string(),
        managed: p.managed,
        auto_name: p.auto_name,
    }
}

/// Claude's coral, the default Claude's colour unless you pick another.
const CLAUDE_HEX: &str = "#d97757";

fn all_views() -> anyhow::Result<Vec<AccountView>> {
    let (cfg, _) = accounts::load()?;
    let main = accounts::main_profile()?;
    let me = identity::for_main();
    // Named in Tandem: its name's initials. Otherwise yours, the way Claude shows them.
    let initials = match (&cfg.main_name, &me) {
        (Some(n), _) => identity::initials(n),
        (None, Some(i)) => identity::initials(&i.full_person()),
        (None, None) => "C".into(),
    };
    let (email, plan, org) = who(me);
    let (main_open, main_running) = accounts::main_state();
    let mut v = vec![AccountView {
        id: main.id.clone(),
        name: main.name.clone(),
        // Its name if you gave it one; otherwise who is signed in.
        title: cfg
            .main_name
            .clone()
            .or_else(|| email.clone())
            .unwrap_or_else(|| "Claude".into()),
        hex: config::color_rgb(&main.color)
            .map(hex)
            .unwrap_or_else(|| CLAUDE_HEX.into()),
        color: main.color.clone(),
        main: true,
        open: main_open,
        running: main_running,
        signin: if email.is_some() { "in" } else { "unknown" },
        since: None,
        email,
        plan,
        org,
        shortcuts: !accounts::existing_shortcuts(&main).is_empty(),
        pinned: accounts::pinned_shortcut(&main).is_some(),
        initials,
        folder: main.data_dir.display().to_string(),
        managed: true,
        auto_name: false,
    }];
    v.extend(cfg.profiles.iter().map(view));
    Ok(v)
}

// ------------------------------------------------------------------ signing in

#[derive(Serialize, Clone)]
struct SigninEvent {
    id: String,
    /// waiting, passed, done, timeout, closed, stopped or error
    stage: &'static str,
    /// On "done": the account's name (possibly just detected) and who signed in.
    name: Option<String>,
    email: Option<String>,
}

fn emit_signin(app: &AppHandle, id: &str, stage: &'static str) {
    let _ = app.emit(
        "signin",
        SigninEvent {
            id: id.to_string(),
            stage,
            name: None,
            email: None,
        },
    );
}

/// Watch for this account's Google sign-in in the background. Only one at a time.
/// Once signed in, an account without a name is named after its organisation (or person).
fn start_signin(app: &AppHandle, install: claude::Install, p: Profile) {
    let stop = Arc::new(AtomicBool::new(false));
    {
        let shared = app.state::<Shared>();
        let mut cur = shared.signin.lock().unwrap();
        if let Some((_, old)) = cur.take() {
            old.store(true, Ordering::Relaxed);
        }
        *cur = Some((p.id.clone(), stop.clone()));
    }
    let app = app.clone();
    std::thread::spawn(move || {
        emit_signin(&app, &p.id, "waiting");
        let r = signin::wait_for_sign_in(&install.alias, &p, Duration::from_secs(15 * 60), &stop, |pr| match pr {
            Progress::LinkPassedOn => emit_signin(&app, &p.id, "passed"),
        });
        let stage = match r {
            Ok(Outcome::SignedIn) => "done",
            Ok(Outcome::TimedOut) => "timeout",
            Ok(Outcome::WindowClosed) => "closed",
            Ok(Outcome::Stopped) => "stopped",
            Err(_) => "error",
        };
        // Claude records who signed in a few seconds after the sign-in.
        let (mut name, mut email) = (None, None);
        if stage == "done"
            && identity::wait_for(&p, Duration::from_secs(30)).is_some()
            && let Ok(Some((named, who))) = accounts::name_from_identity(&install, &p.id)
        {
            name = Some(named.name);
            email = Some(who.email_address);
        }
        {
            let shared = app.state::<Shared>();
            let mut cur = shared.signin.lock().unwrap();
            if cur.as_ref().is_some_and(|(_, s)| Arc::ptr_eq(s, &stop)) {
                *cur = None;
            }
        }
        let _ = app.emit(
            "signin",
            SigninEvent {
                id: p.id.clone(),
                stage,
                name,
                email,
            },
        );
        changed(&app);
    });
}

/// Open (or bring forward) an account. A signed-out account also gets its sign-in watched.
fn open_now(app: &AppHandle, id: &str) -> anyhow::Result<()> {
    let install = claude::find()?;
    if accounts::is_main(id) {
        launch::open(&install.alias, None)?;
        // Pinned through Tandem: its window joins that pin.
        let main = accounts::main_profile()?;
        std::thread::spawn(move || accounts::tag_when_open(&main, Duration::from_secs(30)));
        return Ok(());
    }
    let (cfg, _) = accounts::load()?;
    let mut p = accounts::get(&cfg, id)?.clone();
    if launch::find(Some(&p)).is_none() {
        p = accounts::tidy_folder(&p); // closed: a good moment to give its folder its proper name
    }
    let needs_signin = accounts::status(&p).signin != SignIn::SignedIn;
    launch::open(&install.alias, Some(&p))?;
    // Its own taskbar button as soon as its window shows (the watcher would get there too, later).
    let q = p.clone();
    std::thread::spawn(move || accounts::tag_when_open(&q, Duration::from_secs(30)));
    if needs_signin {
        start_signin(app, install, p);
    }
    Ok(())
}

// ------------------------------------------------------------------ commands for the pages

#[tauri::command]
async fn list_accounts() -> Res<Vec<AccountView>> {
    blocking(all_views).await
}

#[tauri::command]
async fn open_account(app: AppHandle, id: String) -> Res<()> {
    hide_flyout_now(&app);
    let a = app.clone();
    blocking(move || open_now(&a, &id)).await?;
    // Status changes a moment after the window appears.
    let a = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio_sleep(2500).await;
        changed(&a);
    });
    Ok(())
}

async fn tokio_sleep(ms: u64) {
    let _ = tauri::async_runtime::spawn_blocking(move || std::thread::sleep(Duration::from_millis(ms))).await;
}

#[tauri::command]
async fn add_account(app: AppHandle, name: Option<String>, color: Option<String>, shortcuts: bool) -> Res<AccountView> {
    let a = app.clone();
    let v = blocking(move || {
        let install = claude::find()?;
        let p = accounts::create(name.as_deref(), color.as_deref())?;
        if shortcuts {
            let _ = accounts::make_shortcuts(&install, &p, true, true);
        } else {
            accounts::make_icon(&install, &p);
        }
        launch::open(&install.alias, Some(&p))?;
        start_signin(&a, install, p.clone());
        Ok(view(&p))
    })
    .await?;
    changed(&app);
    Ok(v)
}

#[tauri::command]
async fn sign_in_again(app: AppHandle, id: String) -> Res<()> {
    let a = app.clone();
    blocking(move || {
        let install = claude::find()?;
        let (cfg, _) = accounts::load()?;
        let p = accounts::get(&cfg, &id)?.clone();
        launch::open(&install.alias, Some(&p))?;
        start_signin(&a, install, p);
        Ok(())
    })
    .await
}

#[tauri::command]
fn signing_in(app: AppHandle) -> Option<String> {
    app.state::<Shared>()
        .signin
        .lock()
        .unwrap()
        .as_ref()
        .map(|(id, _)| id.clone())
}

#[tauri::command]
fn cancel_sign_in(app: AppHandle) {
    if let Some((_, stop)) = app.state::<Shared>().signin.lock().unwrap().take() {
        stop.store(true, Ordering::Relaxed);
    }
}

#[tauri::command]
async fn rename_account(app: AppHandle, id: String, name: String) -> Res<()> {
    blocking(move || accounts::rename(&claude::find()?, &id, &name).map(|_| ())).await?;
    changed(&app);
    Ok(())
}

#[tauri::command]
async fn set_account_color(app: AppHandle, id: String, color: String) -> Res<()> {
    blocking(move || accounts::set_color(&claude::find()?, &id, &color).map(|_| ())).await?;
    changed(&app);
    Ok(())
}

/// Ask Windows to pin an account to the taskbar. Windows shows its own Yes/No prompt.
/// Returns "pinned", "already", "declined" or "unavailable" (pin it from its taskbar button instead).
#[tauri::command]
async fn pin_account(app: AppHandle, id: String) -> Res<&'static str> {
    let outcome = blocking(move || {
        let install = claude::find()?;
        let p = accounts::find_any(&id)?;
        if accounts::pinned_shortcut(&p).is_some() {
            return Ok("already");
        }
        // Windows pins Start menu entries: make sure there is one, carrying the account's ID.
        let desktop_dir = tandem::shortcut::desktop_dir()?;
        let desktop = accounts::existing_shortcuts(&p)
            .iter()
            .any(|l| l.parent().is_some_and(|d| paths::same_path(d, &desktop_dir)));
        accounts::make_shortcuts(&install, &p, desktop, true)?;
        accounts::tag_open_windows();
        // The helper asks as the account's app, from the front, which we're in a position to allow.
        taskbar::request::let_others_come_forward();
        let out = std::process::Command::new(accounts::opener_exe()?)
            .args(["--pin", &p.id])
            .output()?;
        Ok(match out.status.code().and_then(taskbar::PinOutcome::from_code) {
            Some(taskbar::PinOutcome::Pinned) => {
                accounts::tag_now(&p); // the default Claude's window moves onto its new pin
                "pinned"
            }
            Some(taskbar::PinOutcome::AlreadyPinned) => "already",
            Some(taskbar::PinOutcome::NotPinned) => "declined",
            Some(taskbar::PinOutcome::Unavailable) => {
                // To be pinned by hand, the window needs a button of its own (the default's too).
                accounts::tag_now(&p);
                "unavailable"
            }
            None => anyhow::bail!("Pinning didn't work: {}", String::from_utf8_lossy(&out.stdout).trim()),
        })
    })
    .await?;
    changed(&app);
    Ok(outcome)
}

#[tauri::command]
async fn make_shortcuts(app: AppHandle, id: String) -> Res<Vec<String>> {
    let made = blocking(move || {
        let install = claude::find()?;
        let p = accounts::find_any(&id)?;
        accounts::make_shortcuts(&install, &p, true, true)
    })
    .await?;
    changed(&app);
    Ok(made.iter().map(|p| p.display().to_string()).collect())
}

#[tauri::command]
async fn move_account(app: AppHandle, id: String) -> Res<()> {
    blocking(move || accounts::move_into_tandem(&id).map(|_| ())).await?;
    changed(&app);
    Ok(())
}

#[tauri::command]
async fn remove_account(app: AppHandle, id: String) -> Res<Vec<String>> {
    let done = blocking(move || accounts::remove(&id, false)).await?;
    changed(&app);
    Ok(done)
}

#[tauri::command]
async fn show_folder(id: String) -> Res<()> {
    blocking(move || {
        let dir = if id == "main" {
            paths::main_data_dir()?
        } else {
            let (cfg, _) = accounts::load()?;
            accounts::get(&cfg, &id)?.data_dir.clone()
        };
        std::process::Command::new("explorer.exe").arg(&dir).spawn()?;
        Ok(())
    })
    .await
}

#[derive(Serialize)]
struct Swatch {
    name: &'static str,
    hex: String,
}

#[tauri::command]
fn colors() -> Vec<Swatch> {
    config::COLORS
        .iter()
        .map(|(n, rgb)| Swatch {
            name: n,
            hex: hex(*rgb),
        })
        .collect()
}

#[tauri::command]
fn next_color() -> String {
    accounts::load()
        .map(|(c, _)| c.next_color().to_string())
        .unwrap_or_else(|_| "amber".into())
}

#[derive(Serialize)]
struct CheckView {
    ok: bool,
    text: String,
}

#[derive(Serialize)]
struct AppInfo {
    version: &'static str,
    claude: Option<String>,
    autostart: bool,
    stay_in_tray: bool,
    checks: Vec<CheckView>,
}

#[tauri::command]
async fn app_info(app: AppHandle) -> Res<AppInfo> {
    let autostart = app.autolaunch().is_enabled().unwrap_or(false);
    blocking(move || {
        let claude = claude::find().ok().and_then(|i| i.version().map(str::to_string));
        let checks = accounts::checks()
            .into_iter()
            .map(|c| CheckView { ok: c.ok, text: c.text })
            .collect();
        Ok(AppInfo {
            version: env!("CARGO_PKG_VERSION"),
            claude,
            autostart,
            stay_in_tray: accounts::stays_in_tray(),
            checks,
        })
    })
    .await
}

/// Keep Tandem in the tray when its window closes, or not. Without the tray there is nothing
/// to start with Windows, so that goes off too. Returns the new setting.
#[tauri::command]
fn set_stay_in_tray(app: AppHandle, on: bool) -> Res<bool> {
    accounts::set_stays_in_tray(on).map_err(|e| format!("{e:#}"))?;
    if on {
        if app.tray_by_id(TRAY_ID).is_none() {
            make_tray(&app).map_err(|e| e.to_string())?;
        }
    } else {
        let _ = app.remove_tray_by_id(TRAY_ID);
        hide_flyout_now(&app);
        // (A test copy leaves the real start-with-Windows entry alone.)
        if std::env::var_os("TANDEM_TEST_INSTANCE").is_none() {
            let _ = app.autolaunch().disable();
        }
    }
    Ok(on)
}

#[tauri::command]
fn set_autostart(app: AppHandle, on: bool) -> Res<bool> {
    let al = app.autolaunch();
    let r = if on { al.enable() } else { al.disable() };
    r.map_err(|e| e.to_string())?;
    al.is_enabled().map_err(|e| e.to_string())
}

#[tauri::command]
async fn open_settings(app: AppHandle, page: Option<String>) {
    show_settings(&app, page.as_deref().unwrap_or("accounts"));
}

#[tauri::command]
fn fit_flyout(app: AppHandle, height: f64) {
    *app.state::<Shared>().flyout_height.lock().unwrap() = height.clamp(120.0, 640.0);
    if let Some(w) = app.get_webview_window("flyout")
        && w.is_visible().unwrap_or(false)
    {
        place_flyout(&app, &w);
    }
}

#[tauri::command]
fn hide_flyout(app: AppHandle) {
    hide_flyout_now(&app);
}

#[tauri::command]
fn quit(app: AppHandle) {
    cancel_sign_in(app.clone());
    app.exit(0);
}

// ------------------------------------------------------------------ the flyout

fn hide_flyout_now(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("flyout") {
        let _ = w.hide();
    }
}

fn place_flyout(app: &AppHandle, w: &WebviewWindow) {
    let shared = app.state::<Shared>();
    let height = *shared.flyout_height.lock().unwrap();
    let tray = *shared.tray_rect.lock().unwrap();
    let monitor = tray
        .and_then(|(x, y, tw, th)| app.monitor_from_point(x + tw / 2.0, y + th / 2.0).ok().flatten())
        .or_else(|| app.primary_monitor().ok().flatten());
    let Some(m) = monitor else { return };
    let scale = m.scale_factor();
    let wa = m.work_area();
    let (wx, wy) = (wa.position.x as f64, wa.position.y as f64);
    let (ww, wh) = (wa.size.width as f64, wa.size.height as f64);
    let (fw, fh, margin) = (FLYOUT_WIDTH * scale, height * scale, 12.0 * scale);
    let (cx, cy) = tray
        .map(|(x, y, tw, th)| (x + tw / 2.0, y + th / 2.0))
        .unwrap_or((wx + ww, wy + wh));
    let x = (cx - fw / 2.0).min(wx + ww - fw - margin).max(wx + margin);
    // Taskbar at the top: drop down from it. Otherwise rise above it, like Windows' own flyouts.
    let y = if cy < wy { wy + margin } else { wy + wh - fh - margin };
    let _ = w.set_size(PhysicalSize::new(fw.round() as u32, fh.round() as u32));
    let _ = w.set_position(PhysicalPosition::new(x.round() as i32, y.round() as i32));
}

fn toggle_flyout(app: &AppHandle) {
    let Some(w) = app.get_webview_window("flyout") else {
        return;
    };
    if w.is_visible().unwrap_or(false) {
        let _ = w.hide();
        return;
    }
    // Clicking the tray icon takes focus from an open flyout, which hides it; don't reopen it.
    if let Some(t) = *app.state::<Shared>().hidden_at.lock().unwrap()
        && t.elapsed() < Duration::from_millis(350)
    {
        return;
    }
    place_flyout(app, &w);
    let _ = w.show();
    let _ = w.set_focus();
    let _ = app.emit_to("flyout", "flyout-shown", ());
}

fn make_flyout(app: &AppHandle) -> tauri::Result<()> {
    let w = WebviewWindowBuilder::new(app, "flyout", WebviewUrl::App("flyout.html".into()))
        .title("Tandem")
        .inner_size(FLYOUT_WIDTH, 320.0)
        .decorations(false)
        .resizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .visible(false)
        .focused(false)
        .transparent(true)
        .shadow(true)
        .effects(EffectsBuilder::new().effect(Effect::Acrylic).build());
    let w = match test_browser_args() {
        Some(a) => w.additional_browser_args(&a),
        None => w,
    }
    .build()?;
    let a = app.clone();
    w.on_window_event(move |e| {
        if let WindowEvent::Focused(false) = e
            && let Some(w) = a.get_webview_window("flyout")
            && w.is_visible().unwrap_or(false)
        {
            let _ = w.hide();
            *a.state::<Shared>().hidden_at.lock().unwrap() = Some(Instant::now());
        }
    });
    Ok(())
}

/// For tests: `TANDEM_DEVTOOLS_PORT` opens WebView2's DevTools port, so a test can drive the pages.
/// (WebView2's own `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` isn't honoured everywhere, e.g. on CI.)
/// Every window gets the same arguments, as WebView2 requires for one data folder. They start
/// from wry's defaults, which setting arguments would otherwise drop.
fn test_browser_args() -> Option<String> {
    let port: u16 = std::env::var("TANDEM_DEVTOOLS_PORT").ok()?.parse().ok()?;
    Some(format!(
        "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --autoplay-policy=no-user-gesture-required --remote-debugging-port={port}"
    ))
}

// ------------------------------------------------------------------ the settings window

fn show_settings(app: &AppHandle, page: &str) {
    hide_flyout_now(app);
    if let Some(w) = app.get_webview_window("settings") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        let _ = app.emit_to("settings", "navigate", page.to_string());
        return;
    }
    let init = format!(
        "window.__TANDEM_PAGE = {};",
        serde_json::to_string(page).unwrap_or_else(|_| "\"accounts\"".into())
    );
    // Material surface colour from the first frame, so there is no white flash in dark mode.
    let dark = app.get_webview_window("flyout").and_then(|w| w.theme().ok()) != Some(tauri::Theme::Light);
    let s = if dark { SURFACE_DARK } else { SURFACE_LIGHT };
    let built = WebviewWindowBuilder::new(app, "settings", WebviewUrl::App("settings.html".into()))
        .title("Tandem")
        .inner_size(840.0, 620.0)
        .min_inner_size(680.0, 480.0)
        .background_color(tauri::window::Color(s[0], s[1], s[2], 255))
        .initialization_script(&init)
        .center();
    let built = match test_browser_args() {
        Some(a) => built.additional_browser_args(&a),
        None => built,
    }
    .build();
    if let Ok(w) = built {
        paint_title_bar(&w);
        let w2 = w.clone();
        w.on_window_event(move |e| match e {
            WindowEvent::ThemeChanged(_) => paint_title_bar(&w2),
            // Not staying in the tray: closing the window is quitting Tandem.
            WindowEvent::CloseRequested { .. } if !accounts::stays_in_tray() => {
                quit(w2.app_handle().clone());
            }
            _ => {}
        });
    }
}

// Material 3 surface / on-surface / outline-variant, the same as app.css.
const SURFACE_DARK: [u8; 3] = [0x17, 0x13, 0x0e];
const SURFACE_LIGHT: [u8; 3] = [0xff, 0xf8, 0xf4];
const ON_SURFACE_DARK: [u8; 3] = [0xeb, 0xe1, 0xd8];
const ON_SURFACE_LIGHT: [u8; 3] = [0x1f, 0x1b, 0x16];
const OUTLINE_VARIANT_DARK: [u8; 3] = [0x4f, 0x45, 0x39];
const OUTLINE_VARIANT_LIGHT: [u8; 3] = [0xd3, 0xc4, 0xb4];

/// Paint the Windows title bar in the page's surface colour, so window and content read as one.
fn paint_title_bar(w: &WebviewWindow) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DwmSetWindowAttribute,
    };
    let dark = w.theme().ok() != Some(tauri::Theme::Light);
    let (bg, fg, edge) = if dark {
        (SURFACE_DARK, ON_SURFACE_DARK, OUTLINE_VARIANT_DARK)
    } else {
        (SURFACE_LIGHT, ON_SURFACE_LIGHT, OUTLINE_VARIANT_LIGHT)
    };
    let Ok(h) = w.hwnd() else { return };
    let hwnd = HWND(h.0);
    let colorref = |c: [u8; 3]| u32::from(c[0]) | (u32::from(c[1]) << 8) | (u32::from(c[2]) << 16);
    for (attr, c) in [
        (DWMWA_CAPTION_COLOR, bg),
        (DWMWA_TEXT_COLOR, fg),
        (DWMWA_BORDER_COLOR, edge),
    ] {
        let v = colorref(c);
        unsafe {
            let _ = DwmSetWindowAttribute(hwnd, attr, &v as *const u32 as *const core::ffi::c_void, 4);
        }
    }
}

// ------------------------------------------------------------------ the tray icon

fn build_menu(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let main = accounts::load()
        .ok()
        .and_then(|(c, _)| c.main_name)
        .or_else(|| identity::for_main().map(|i| i.email_address))
        .unwrap_or_else(|| "Claude (default)".into());
    let mut b = MenuBuilder::new(app).text("open:main", main);
    if let Ok((cfg, _)) = accounts::load() {
        for p in &cfg.profiles {
            b = b.text(format!("open:{}", p.id), &p.name);
        }
    }
    b.separator()
        .text("add", "Add account…")
        .text("settings", "Settings")
        .separator()
        .text("quit", "Quit Tandem")
        .build()
}

fn refresh_tray_menu(app: &AppHandle) {
    if let Some(tray) = app.tray_by_id(TRAY_ID)
        && let Ok(menu) = build_menu(app)
    {
        let _ = tray.set_menu(Some(menu));
    }
}

fn make_tray(app: &AppHandle) -> tauri::Result<()> {
    let icon = tauri::image::Image::from_bytes(include_bytes!("../icons/tray.png"))?;
    TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon)
        .tooltip("Tandem: your Claude accounts")
        .menu(&build_menu(app)?)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            let id = event.id().as_ref().to_string();
            match id.as_str() {
                "add" => show_settings(app, "add"),
                "settings" => show_settings(app, "accounts"),
                "quit" => quit(app.clone()),
                _ => {
                    if let Some(account) = id.strip_prefix("open:") {
                        let (a, account) = (app.clone(), account.to_string());
                        std::thread::spawn(move || {
                            let _ = open_now(&a, &account);
                        });
                    }
                }
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                rect,
                ..
            } = event
            {
                let app = tray.app_handle();
                let pos = rect.position.to_physical::<f64>(1.0);
                let size = rect.size.to_physical::<f64>(1.0);
                *app.state::<Shared>().tray_rect.lock().unwrap() = Some((pos.x, pos.y, size.width, size.height));
                toggle_flyout(app);
            }
        })
        .build(app)?;
    Ok(())
}

/// The settings page asked for with `--page=<name>`; Accounts otherwise.
fn page_arg(args: &[String]) -> String {
    args.iter()
        .find_map(|a| a.strip_prefix("--page="))
        .filter(|p| ["accounts", "add", "general", "about"].contains(p))
        .unwrap_or("accounts")
        .to_string()
}

fn main() {
    let mut builder = tauri::Builder::default();
    // UI tests run their own copy next to a real one; everyone else gets exactly one Tandem.
    if std::env::var_os("TANDEM_TEST_INSTANCE").is_none() {
        // Starting Tandem again shows it: `--flyout` for the account list, `--page=add` (etc.) for settings.
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            if argv.iter().any(|a| a == "--flyout") {
                toggle_flyout(app);
            } else {
                show_settings(app, &page_arg(&argv));
            }
        }));
    }
    builder
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--background"]),
        ))
        .manage(Shared {
            tray_rect: Mutex::new(None),
            hidden_at: Mutex::new(None),
            flyout_height: Mutex::new(320.0),
            signin: Mutex::new(None),
        })
        .invoke_handler(tauri::generate_handler![
            list_accounts,
            open_account,
            add_account,
            sign_in_again,
            signing_in,
            cancel_sign_in,
            rename_account,
            set_account_color,
            pin_account,
            make_shortcuts,
            move_account,
            remove_account,
            show_folder,
            colors,
            next_color,
            app_info,
            set_autostart,
            set_stay_in_tray,
            open_settings,
            fit_flyout,
            hide_flyout,
            quit,
        ])
        .setup(|app| {
            let handle = app.handle();
            make_flyout(handle)?;
            let in_tray = accounts::stays_in_tray();
            if in_tray {
                make_tray(handle)?;
            }
            // Housekeeping off the UI thread: point shortcuts at this copy of Tandem (after an
            // update or reinstall), and give closed accounts' folders their proper names.
            let h = handle.clone();
            std::thread::spawn(move || {
                if let Ok(install) = claude::find() {
                    accounts::repair_shortcuts(&install);
                }
                if let Ok((cfg, _)) = accounts::load() {
                    for p in cfg.profiles.iter().filter(|p| launch::find(Some(p)).is_none()) {
                        accounts::tidy_folder(p);
                    }
                }
                changed(&h);
                // From then on, keep each account's windows on its own taskbar button. Claude can
                // make new windows (say, after it updates), so look every couple of seconds.
                loop {
                    accounts::tag_open_windows();
                    std::thread::sleep(Duration::from_secs(2));
                }
            });
            // Started by hand: show the window. Started with Windows: stay quietly in the tray.
            let args: Vec<String> = std::env::args().collect();
            if args.iter().any(|a| a == "--flyout") {
                toggle_flyout(handle);
            } else if !args.iter().any(|a| a == "--background") || !in_tray {
                // (Started with Windows but no tray to wait in: show the window rather than
                // run invisibly. Turning the tray off also turns starting with Windows off.)
                show_settings(handle, &page_arg(&args));
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("Tandem couldn't start")
        .run(|_app, event| {
            // Closing the settings window keeps Tandem in the tray; only Quit ends it.
            if let tauri::RunEvent::ExitRequested { api, code: None, .. } = event {
                api.prevent_exit();
            }
        });
}
