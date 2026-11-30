//! Each account's own taskbar button, and pinning it.
//!
//! Windows puts windows that share an AppUserModelID under one taskbar button. Every window of an
//! app carries the app's, so all accounts would share the default window's button. Tandem gives each
//! account an ID of its own, on its windows and its shortcuts, so each account gets its own button
//! and a pinned account lights up when its window is open. The windows also say what a pin should
//! run (`tandem-open <account>`), its name and its icon, for when someone pins the button itself.

use anyhow::Result;
use std::mem::ManuallyDrop;
use std::path::Path;
use windows::Win32::Foundation::{HWND, PROPERTYKEY};
use windows::Win32::Storage::EnhancedStorage::{
    PKEY_AppUserModel_ID, PKEY_AppUserModel_RelaunchCommand, PKEY_AppUserModel_RelaunchDisplayNameResource,
    PKEY_AppUserModel_RelaunchIconResource,
};
use windows::Win32::System::Com::StructuredStorage::{
    PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0, PropVariantClear, PropVariantToBSTR,
};
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::SHStrDupW;
use windows::core::HSTRING;

/// The taskbar identity of an account (or an app's default window, "main"): `Tandem.Claude.work`.
/// Its id never changes, so neither does this, and Claude's are the same as before Tandem knew
/// other apps.
pub fn app_id(app_name: &str, account_id: &str) -> String {
    let app: String = app_name.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    format!("Tandem.{app}.{account_id}")
}

/// Store a string property (or clear it with `None`).
pub(crate) fn set_prop(store: &IPropertyStore, key: &PROPERTYKEY, value: Option<&str>) -> Result<()> {
    unsafe {
        let mut v = match value {
            Some(s) => PROPVARIANT {
                Anonymous: PROPVARIANT_0 {
                    Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                        vt: VT_LPWSTR,
                        wReserved1: 0,
                        wReserved2: 0,
                        wReserved3: 0,
                        // Copied with CoTaskMemAlloc; PropVariantClear frees it.
                        Anonymous: PROPVARIANT_0_0_0 {
                            pwszVal: SHStrDupW(&HSTRING::from(s))?,
                        },
                    }),
                },
            },
            None => PROPVARIANT::default(),
        };
        let r = store.SetValue(key, &v);
        let _ = PropVariantClear(&mut v);
        Ok(r?)
    }
}

/// Read a string property; `None` when it isn't set.
pub(crate) fn get_prop(store: &IPropertyStore, key: &PROPERTYKEY) -> Option<String> {
    unsafe {
        let mut v = store.GetValue(key).ok()?;
        let s = PropVariantToBSTR(&v).ok().map(|b| b.to_string());
        let _ = PropVariantClear(&mut v);
        s.filter(|s| !s.is_empty())
    }
}

/// What a pinned button runs, and how it looks.
#[derive(Debug, Clone, PartialEq)]
pub struct Relaunch {
    /// A full command line, e.g. `"C:\…\tandem-open.exe" work`.
    pub command: String,
    pub name: String,
    /// An icon resource, e.g. `C:\…\work-amber.ico,0`.
    pub icon: Option<String>,
}

impl Relaunch {
    /// `key` is what `tandem-open` is given (an account id, or "<app>:main"); `title` is what
    /// the pin is called, e.g. "Claude (Work)".
    pub fn new(opener: &Path, key: &str, title: &str, icon: Option<&Path>) -> Relaunch {
        Relaunch {
            command: format!("\"{}\" {key}", opener.display()),
            name: title.to_string(),
            icon: icon.map(|i| format!("{},0", i.display())),
        }
    }
}

/// A window's own taskbar ID (`None` when it uses its program's).
pub fn window_app_id(h: HWND) -> Option<String> {
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(h).ok()?;
        get_prop(&store, &PKEY_AppUserModel_ID)
    }
}

/// Put a window under the account's taskbar button. This works on other programs' windows too.
/// Returns whether anything changed.
pub fn tag_window(h: HWND, app_id: &str, relaunch: &Relaunch) -> Result<bool> {
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(h)?;
        let same = get_prop(&store, &PKEY_AppUserModel_ID).as_deref() == Some(app_id)
            && get_prop(&store, &PKEY_AppUserModel_RelaunchCommand).as_deref() == Some(&relaunch.command)
            && get_prop(&store, &PKEY_AppUserModel_RelaunchDisplayNameResource).as_deref() == Some(&relaunch.name)
            && get_prop(&store, &PKEY_AppUserModel_RelaunchIconResource) == relaunch.icon;
        if same {
            return Ok(false);
        }
        // The relaunch details first: the taskbar reads them when the ID changes.
        set_prop(&store, &PKEY_AppUserModel_RelaunchCommand, Some(&relaunch.command))?;
        set_prop(
            &store,
            &PKEY_AppUserModel_RelaunchDisplayNameResource,
            Some(&relaunch.name),
        )?;
        set_prop(
            &store,
            &PKEY_AppUserModel_RelaunchIconResource,
            relaunch.icon.as_deref(),
        )?;
        set_prop(&store, &PKEY_AppUserModel_ID, Some(app_id))?;
        Ok(true)
    }
}

// ------------------------------------------------------------------ asking Windows to pin

/// How a pin request ended. Also `tandem-open --pin`'s exit code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum PinOutcome {
    Pinned = 0,
    AlreadyPinned = 10,
    /// The person said no, or Windows turned the request down.
    NotPinned = 11,
    /// This Windows can't pin for apps (no taskbar, an older version, or a policy).
    Unavailable = 12,
}

impl PinOutcome {
    pub fn from_code(code: i32) -> Option<PinOutcome> {
        [Self::Pinned, Self::AlreadyPinned, Self::NotPinned, Self::Unavailable]
            .into_iter()
            .find(|o| *o as i32 == code)
    }
}

/// Ask Windows to pin "this app" to the taskbar, which shows its own Yes/No prompt.
///
/// "This app" is whatever the process's AppUserModelID names, and Windows needs a Start menu
/// shortcut with that ID. So `tandem-open --pin` takes the account's ID before it shows anything,
/// then calls this from a window in the foreground.
pub mod request {
    use super::PinOutcome;
    use anyhow::{Result, anyhow};
    use std::sync::mpsc;
    use std::time::Duration;
    use windows::UI::Shell::{ITaskbarManagerDesktopAppSupportStatics, TaskbarManager};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::WinRT::RoGetActivationFactory;
    use windows::Win32::UI::Input::KeyboardAndMouse::{KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VK_F24, keybd_event};
    use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::{HSTRING, w};
    use windows_future::{AsyncOperationCompletedHandler, IAsyncOperation};

    /// Take on an account's taskbar identity. Call before showing any window.
    pub fn become_app(app_id: &str) -> Result<()> {
        unsafe { Ok(SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(app_id))?) }
    }

    /// Called by the app in front (Tandem's window, just clicked) so the helper it starts may
    /// come to the front itself, which Windows needs before it asks about pinning.
    pub fn let_others_come_forward() {
        unsafe {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
        }
    }

    fn taskbar() -> Option<TaskbarManager> {
        // TaskbarManager is a Windows Runtime class: this thread needs COM (a UI apartment) first.
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
            );
        }
        // Windows that let desktop apps use TaskbarManager say so with this extra interface.
        let desktop_ok: windows::core::Result<ITaskbarManagerDesktopAppSupportStatics> =
            unsafe { RoGetActivationFactory(&HSTRING::from("Windows.UI.Shell.TaskbarManager")) };
        desktop_ok.ok()?;
        let tm = TaskbarManager::GetDefault().ok()?;
        tm.IsSupported().unwrap_or(false).then_some(tm)
    }

    fn wait(op: IAsyncOperation<bool>, timeout: Duration) -> Result<bool> {
        let (tx, rx) = mpsc::channel();
        op.SetCompleted(&AsyncOperationCompletedHandler::new(move |op, _| {
            let _ = tx.send(op.as_ref().map(|o| o.GetResults()));
            Ok(())
        }))?;
        // Keep this window's messages moving while Windows shows its prompt.
        let end = std::time::Instant::now() + timeout;
        loop {
            if let Ok(r) = rx.try_recv() {
                return r.ok_or_else(|| anyhow!("no result"))?.map_err(Into::into);
            }
            if std::time::Instant::now() > end {
                return Err(anyhow!("Windows didn't answer"));
            }
            pump(Duration::from_millis(50));
        }
    }

    /// Handle this thread's window messages for a while.
    fn pump(for_: Duration) {
        let end = std::time::Instant::now() + for_;
        while std::time::Instant::now() < end {
            unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                let _ = MsgWaitForMultipleObjects(None, false, 20, QS_ALLINPUT);
            }
        }
    }

    extern "system" fn wndproc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(h, m, wp, lp) }
    }

    /// A tiny invisible window at the mouse, so this process is "in the foreground".
    fn foreground_window() -> Result<HWND> {
        unsafe {
            let class = w!("TandemPinRequest");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                lpszClassName: class,
                ..Default::default()
            };
            RegisterClassW(&wc);
            let mut at = windows::Win32::Foundation::POINT::default();
            let _ = GetCursorPos(&mut at);
            let h = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_LAYERED,
                class,
                w!("Tandem"),
                WS_POPUP | WS_VISIBLE,
                at.x,
                at.y,
                1,
                1,
                None,
                None,
                None,
                None,
            )?;
            let _ = SetLayeredWindowAttributes(h, windows::Win32::Foundation::COLORREF(0), 0, LWA_ALPHA);
            // Windows lets the process that sent the last input take the front. A press of F24, a
            // key no keyboard has and nothing listens to, makes that us.
            for _ in 0..3 {
                keybd_event(VK_F24.0 as u8, 0, KEYBD_EVENT_FLAGS(0), 0);
                keybd_event(VK_F24.0 as u8, 0, KEYEVENTF_KEYUP, 0);
                let _ = SetForegroundWindow(h);
                pump(Duration::from_millis(150));
                if GetForegroundWindow() == h {
                    break;
                }
            }
            Ok(h)
        }
    }

    /// Ask to pin the app this process has become (see `become_app`).
    pub fn pin_current_app() -> Result<PinOutcome> {
        let Some(tm) = taskbar() else {
            println!("Windows' taskbar pinning isn't available to desktop apps here");
            return Ok(PinOutcome::Unavailable);
        };
        let h = foreground_window()?;
        let result = (|| {
            if wait(tm.IsCurrentAppPinnedAsync()?, Duration::from_secs(10))? {
                return Ok(PinOutcome::AlreadyPinned);
            }
            if !tm.IsPinningAllowed().unwrap_or(false) {
                // Said for whoever reads the helper's output: usually it means we weren't in front.
                let in_front = unsafe { GetForegroundWindow() == h };
                println!("Windows says pinning isn't allowed now (Tandem's request in front: {in_front})");
                return Ok(PinOutcome::Unavailable);
            }
            Ok(if wait(tm.RequestPinCurrentAppAsync()?, Duration::from_secs(300))? {
                PinOutcome::Pinned
            } else {
                PinOutcome::NotPinned
            })
        })();
        unsafe {
            let _ = DestroyWindow(h);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_OVERLAPPEDWINDOW,
    };
    use windows::core::w;

    #[test]
    fn ids_and_relaunch_details() {
        assert_eq!(
            app_id("Claude", "work"),
            "Tandem.Claude.work",
            "unchanged from Claude-only Tandem"
        );
        assert_eq!(app_id("Some App", "main"), "Tandem.SomeApp.main");
        let r = Relaunch::new(
            Path::new(r"C:\T\tandem-open.exe"),
            "work",
            "Claude (Work)",
            Some(Path::new(r"C:\T\icons\work-amber.ico")),
        );
        assert_eq!(r.command, r#""C:\T\tandem-open.exe" work"#);
        assert_eq!(r.name, "Claude (Work)");
        assert_eq!(r.icon.as_deref(), Some(r"C:\T\icons\work-amber.ico,0"));
        assert_eq!(PinOutcome::from_code(10), Some(PinOutcome::AlreadyPinned));
        assert_eq!(PinOutcome::from_code(3), None);
    }

    #[test]
    fn tags_a_window_once() {
        unsafe {
            // A hidden window of our own stands in for Claude's (the same call works across processes).
            let h = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("tandem test"),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                10,
                10,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            assert_eq!(window_app_id(h), None);
            let r = Relaunch::new(Path::new(r"C:\T\tandem-open.exe"), "t", "T", None);
            assert!(tag_window(h, "Tandem.Claude.t", &r).unwrap());
            assert_eq!(window_app_id(h).as_deref(), Some("Tandem.Claude.t"));
            assert!(
                !tag_window(h, "Tandem.Claude.t", &r).unwrap(),
                "nothing to change the second time"
            );
            let renamed = Relaunch::new(Path::new(r"C:\T\tandem-open.exe"), "t", "T2", None);
            assert!(tag_window(h, "Tandem.Claude.t", &renamed).unwrap());
            let _ = DestroyWindow(h);
        }
    }
}
