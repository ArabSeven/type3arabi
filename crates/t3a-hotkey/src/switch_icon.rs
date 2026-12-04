//! The always-visible switch icon (docs/05 §6.2, `appearance.switch_icon`): a notification-area icon
//! owned by the companion, so that someone who does not know Ctrl+Alt+A (or Win+Space) can reach
//! Type3arabi with one click, even before they have used it once. The ع / A mode icon of the input
//! indicator (t3a-tip `langbar.rs`) is still the mode icon; this one only switches keyboards.
//!
//! Left click: back to the app the user was in, switched to Type3arabi (or, if it already uses
//! Type3arabi, back to the keyboard it had, English first), exactly as the global hotkey does.
//! Clicking the icon makes the taskbar (or the overflow) the foreground window, so the app is the
//! one that was in front when the pointer reached the icon, else the highest app window in the
//! z-order (`last_app_window`); the switch runs 150 ms later, once the overflow has closed
//! (`begin_switch` / `finish_switch`). No hooks (R5). Windows puts new notification icons in the
//! overflow (^); only the user can pin one to the taskbar, so the docs say how.
//! Right click: a short menu (switch, Typing shortcuts…, Settings…, Hide this icon).
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use t3a_hotkey::switcher::{
    self, CMD_HIDE, CMD_KEEP_VISIBLE, CMD_SETTINGS, CMD_SHORTCUTS, CMD_SWITCH, SEPARATOR,
};
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NIM_SETVERSION, NOTIFYICONDATAW, NOTIFYICON_VERSION_4,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, EnumWindows, GetClassNameW, GetForegroundWindow,
    GetMenuItemCount, GetMenuItemInfoW, GetSystemMetrics, GetWindowLongW, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, LoadImageW, PostMessageW,
    RegisterWindowMessageW, SetForegroundWindow, SetMenuItemInfoW, TrackPopupMenuEx, GWL_EXSTYLE,
    HICON, IMAGE_ICON, LR_DEFAULTCOLOR, MENUITEMINFOW, MFT_RIGHTJUSTIFY, MFT_RIGHTORDER,
    MF_SEPARATOR, MF_STRING, MIIM_FTYPE, SM_CXSMICON, SM_CYSMICON, TPM_BOTTOMALIGN, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, WM_CONTEXTMENU, WM_MOUSEMOVE, WM_NULL, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT,
};
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

/// The icon's callback message (`NOTIFYICONDATAW::uCallbackMessage`).
pub const WM_APP_ICON: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 2;
const ICON_ID: u32 = 1;
/// The brand icon (`101 ICON` in build.rs).
const IDI_BRAND: u16 = 101;
/// `NIN_SELECT` (left click) and `NIN_KEYSELECT` (Enter / Space on the focused icon), version 4.
const NIN_SELECT: u32 = 0x400;
const NIN_KEYSELECT: u32 = 0x401;

static SHOWN: AtomicBool = AtomicBool::new(false);
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

fn arabic_ui() -> bool {
    // SAFETY: no preconditions.
    let lang = unsafe { GetUserDefaultUILanguage() };
    lang & 0x3ff == 0x01 // LANG_ARABIC (primary language id)
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// `TaskbarCreated`: Explorer restarted, every notification icon must be added again.
pub fn taskbar_created() -> u32 {
    let mut m = TASKBAR_CREATED.load(Ordering::Relaxed);
    if m == 0 {
        // SAFETY: registers (or looks up) a named message; no preconditions.
        m = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        TASKBAR_CREATED.store(m, Ordering::Relaxed);
    }
    m
}

fn data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        ..Default::default()
    }
}

/// Show, update or remove the icon to match `appearance.switch_icon`. `hotkey` = the registered
/// global hotkey, named in the tooltip. `force` re-adds it (after `TaskbarCreated`).
pub fn sync(hwnd: HWND, show: bool, hotkey: Option<&str>, force: bool) {
    // SAFETY: Shell_NotifyIconW with a fully initialised struct for our own window; the icon
    // handle comes from our own module's resources.
    unsafe {
        if !show {
            if SHOWN.swap(false, Ordering::Relaxed) {
                let _ = Shell_NotifyIconW(NIM_DELETE, &data(hwnd));
            }
            return;
        }
        let mut nid = data(hwnd);
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        nid.uCallbackMessage = WM_APP_ICON;
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let size = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
        let icon = LoadImageW(
            Some(hinst.into()),
            PCWSTR(IDI_BRAND as usize as *const u16),
            IMAGE_ICON,
            size.0,
            size.1,
            LR_DEFAULTCOLOR,
        )
        .map(|h| HICON(h.0))
        .unwrap_or_default();
        nid.hIcon = icon;
        // Whole-field writes: NOTIFYICONDATAW is packed on x86 (no references into it).
        let mut tip = [0u16; 128];
        for (d, c) in tip
            .iter_mut()
            .zip(switcher::tooltip(arabic_ui(), hotkey).encode_utf16())
        {
            *d = c;
        }
        nid.szTip = tip;
        let added = if SHOWN.load(Ordering::Relaxed) && !force {
            Shell_NotifyIconW(NIM_MODIFY, &nid).as_bool()
        } else {
            Shell_NotifyIconW(NIM_ADD, &nid).as_bool()
                || Shell_NotifyIconW(NIM_MODIFY, &nid).as_bool()
        };
        if added {
            nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            let _ = Shell_NotifyIconW(NIM_SETVERSION, &nid);
        }
        SHOWN.store(added, Ordering::Relaxed);
        if !icon.is_invalid() {
            let _ = windows::Win32::UI::WindowsAndMessaging::DestroyIcon(icon);
        }
    }
}

/// What a message to `WM_APP_ICON` asks for.
pub enum Event {
    Hover,
    Switch,
    Menu(i32, i32),
    None,
}

/// Decode the version-4 callback: `lParam` low word = event, `wParam` = anchor x / y.
pub fn event(w: WPARAM, l: LPARAM) -> Event {
    match (l.0 as u32) & 0xFFFF {
        NIN_SELECT | NIN_KEYSELECT => Event::Switch,
        WM_MOUSEMOVE => Event::Hover,
        WM_CONTEXTMENU => Event::Menu(
            (w.0 & 0xFFFF) as u16 as i16 as i32,
            ((w.0 >> 16) & 0xFFFF) as u16 as i16 as i32,
        ),
        _ => Event::None,
    }
}

/// Could `h` be the app the user was typing in? Visible, not minimised, not cloaked, not a tool
/// window or a click-through / never-activated overlay (game, GPU and chat overlays sit on top of
/// the z-order that way), not the shell and not ours. `topmost`: always-on-top windows count too.
fn is_app_window(h: HWND, topmost: bool) -> bool {
    // SAFETY: read-only queries on a window handle (a stale handle just fails them).
    unsafe {
        if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
            return false;
        }
        let mut skip = WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0 | WS_EX_TRANSPARENT.0;
        if !topmost {
            skip |= WS_EX_TOPMOST.0;
        }
        if GetWindowLongW(h, GWL_EXSTYLE) as u32 & skip != 0 {
            return false;
        }
        let mut r = RECT::default();
        if GetWindowRect(h, &mut r).is_err() || r.right <= r.left || r.bottom <= r.top {
            return false;
        }
        let mut cloaked = 0u32;
        if DwmGetWindowAttribute(
            h,
            DWMWA_CLOAKED,
            (&mut cloaked as *mut u32).cast(),
            std::mem::size_of::<u32>() as u32,
        )
        .is_ok()
            && cloaked != 0
        {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == std::process::id() {
            return false;
        }
        let mut class = [0u16; 128];
        let n = GetClassNameW(h, &mut class).max(0) as usize;
        !switcher::is_shell_class(&String::from_utf16_lossy(&class[..n]))
    }
}

/// The foreground window when the pointer last moved onto the icon, and when (message thread only).
/// Hovering does not change the foreground window, so this is the app the user was in; the click
/// that follows makes the taskbar the foreground window.
static HOVER_APP: AtomicIsize = AtomicIsize::new(0);
static HOVER_AT: AtomicU64 = AtomicU64::new(0);
/// How long a hover sighting stays good for the next click.
const HOVER_FRESH_MS: u64 = 15_000;

fn now_ms() -> u64 {
    // SAFETY: no preconditions.
    unsafe { GetTickCount64() }
}

/// `WM_MOUSEMOVE` over the icon: remember the app in front, if it is one.
pub fn hovered() {
    // SAFETY: no preconditions.
    let fg = unsafe { GetForegroundWindow() };
    if !fg.is_invalid() && is_app_window(fg, true) {
        HOVER_APP.store(fg.0 as isize, Ordering::Relaxed);
        HOVER_AT.store(now_ms(), Ordering::Relaxed);
    }
}

/// The app the user was in before clicking the icon: the one seen on hover if fresh, else the
/// highest app window in the z-order (ordinary windows before always-on-top ones). No hooks (R5).
pub fn last_app_window() -> Option<HWND> {
    let seen = HWND(HOVER_APP.load(Ordering::Relaxed) as *mut _);
    let fresh = now_ms().saturating_sub(HOVER_AT.load(Ordering::Relaxed)) < HOVER_FRESH_MS;
    // SAFETY: IsWindow has no preconditions.
    if fresh && unsafe { IsWindow(Some(seen)) }.as_bool() && is_app_window(seen, true) {
        return Some(seen);
    }
    struct Found(Option<HWND>, bool);
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        // SAFETY: `l` is the `Found` that `last_app_window` passed and outlives EnumWindows.
        let found = unsafe { &mut *(l.0 as *mut Found) };
        if is_app_window(h, found.1) {
            found.0 = Some(h);
            return BOOL(0);
        }
        BOOL(1)
    }
    for topmost in [false, true] {
        let mut found = Found(None, topmost);
        // SAFETY: the callback only uses `found` while EnumWindows runs (stopping early = Err).
        let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut found as *mut Found as isize)) };
        if found.0.is_some() {
            return found.0;
        }
    }
    None
}

/// "class, pid, exstyle" of a window, for `--last-app` diagnostics (no titles: R8).
pub fn describe(h: HWND) -> String {
    // SAFETY: read-only queries on a window handle.
    unsafe {
        let mut class = [0u16; 128];
        let n = GetClassNameW(h, &mut class).max(0) as usize;
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        format!(
            "{} pid {pid} exstyle {:08X}",
            String::from_utf16_lossy(&class[..n]),
            GetWindowLongW(h, GWL_EXSTYLE) as u32
        )
    }
}

/// The timer that finishes a switch (`finish_switch`), on the companion's window.
pub const SWITCH_TIMER: usize = 2;
/// The app a click is switching (message thread only).
static PENDING: AtomicIsize = AtomicIsize::new(0);

/// A click on the icon: bring back the app the user was in, then switch it 150 ms later
/// (`finish_switch`), once the notification-area overflow (if the icon was clicked there) has
/// closed and stopped taking the foreground back. The app must be in front for Windows to apply
/// the keyboard change to it.
pub fn begin_switch(hwnd: HWND) {
    let Some(app) = last_app_window() else {
        return;
    };
    PENDING.store(app.0 as isize, Ordering::Relaxed);
    // SAFETY: a click on our notification icon gives this process the right to set the foreground
    // window (the shell allows it for the icon's owner); the timer is on our own window.
    unsafe {
        let _ = SetForegroundWindow(app);
        SetTimer(Some(hwnd), SWITCH_TIMER, 150, None);
    }
}

/// `WM_TIMER` `SWITCH_TIMER`: the app in front again, hand it to `toggle` (the hotkey's switch).
pub fn finish_switch(hwnd: HWND, toggle: impl Fn(HWND)) {
    let app = HWND(PENDING.swap(0, Ordering::Relaxed) as *mut _);
    // SAFETY: timer and window calls on our own window and a top-level window handle.
    unsafe {
        let _ = KillTimer(Some(hwnd), SWITCH_TIMER);
        if app.is_invalid() || !IsWindow(Some(app)).as_bool() {
            return;
        }
        let fg = GetForegroundWindow();
        if fg != app {
            // The overflow / taskbar took the foreground back after the click. Joining the
            // foreground thread's input state for the call lets the app come back in front
            // (AttachThreadInput, documented user32; no hook, nothing injected: R5).
            let fg_thread = GetWindowThreadProcessId(fg, None);
            let me = GetCurrentThreadId();
            let joined = fg_thread != 0
                && fg_thread != me
                && AttachThreadInput(me, fg_thread, true).as_bool();
            let _ = SetForegroundWindow(app);
            if joined {
                let _ = AttachThreadInput(me, fg_thread, false);
            }
        }
    }
    toggle(app);
}

/// Show the right-click menu at (x, y); returns the chosen command, if any.
pub fn menu(hwnd: HWND, x: i32, y: i32, hotkey: Option<&str>) -> Option<u32> {
    let rtl = arabic_ui();
    // SAFETY: a popup menu we create, fill, track and destroy here, owned by our own window.
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        for (id, text) in switcher::menu(rtl, hotkey) {
            if id == SEPARATOR {
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            } else {
                let t = wide(&text);
                let _ = AppendMenuW(menu, MF_STRING, id as usize, PCWSTR(t.as_ptr()));
            }
        }
        if rtl {
            // Arabic reads right to left (AppendMenuW ignores MFT_RIGHTORDER; t3a-tip langbar.rs).
            for pos in 0..GetMenuItemCount(Some(menu)).max(0) as u32 {
                let mut info = MENUITEMINFOW {
                    cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
                    fMask: MIIM_FTYPE,
                    ..Default::default()
                };
                if GetMenuItemInfoW(menu, pos, true, &mut info).is_ok() {
                    info.fType |= MFT_RIGHTORDER | MFT_RIGHTJUSTIFY;
                    let _ = SetMenuItemInfoW(menu, pos, true, &info);
                }
            }
        }
        // The documented dance for notification-icon menus: foreground first so the menu closes on
        // a click elsewhere, WM_NULL after so a second right click works.
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenuEx(
            menu,
            (TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN).0,
            x,
            y,
            hwnd,
            None,
        );
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        let cmd = cmd.0 as u32;
        [
            CMD_SWITCH,
            CMD_SHORTCUTS,
            CMD_SETTINGS,
            CMD_KEEP_VISIBLE,
            CMD_HIDE,
        ]
        .contains(&cmd)
        .then_some(cmd)
    }
}

/// Open Windows' Taskbar settings ("Other system tray icons"): Windows lets only the user move a
/// notification icon out of the overflow, so this is the whole help we give (docs/05 §6.2; never
/// the undocumented `NotifyIconSettings` registry).
pub fn open_taskbar_settings(hwnd: HWND) {
    use windows::Win32::UI::Shell::{ShellExecuteW, NIF_INFO, NIIF_INFO};
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    // The steps, as a notification from our icon: the page opens with the section collapsed.
    let (title, text) = switcher::keep_visible_tip(arabic_ui());
    let mut nid = data(hwnd);
    nid.uFlags = NIF_INFO;
    nid.dwInfoFlags = NIIF_INFO;
    // Whole-field writes: NOTIFYICONDATAW is packed on x86 (no references into it).
    let mut info = [0u16; 256];
    for (d, c) in info.iter_mut().take(255).zip(text.encode_utf16()) {
        *d = c;
    }
    nid.szInfo = info;
    let mut info_title = [0u16; 64];
    for (d, c) in info_title.iter_mut().take(63).zip(title.encode_utf16()) {
        *d = c;
    }
    nid.szInfoTitle = info_title;
    // SAFETY: NIM_MODIFY on our own icon with a fully initialised struct.
    let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) };
    // SAFETY: ShellExecuteW with static NUL-terminated strings.
    let r = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            w!("ms-settings:taskbar"),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    if r.0 as isize <= 32 {
        t3a_paths::log_error("switch icon: could not open the taskbar settings");
    }
}

/// Start the Settings app next to this exe, on `page` if given.
pub fn open_settings(page: Option<&str>) {
    let Some(exe) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("Type3arabi Settings.exe")))
        .filter(|p| p.exists())
    else {
        t3a_paths::log_error("switch icon: the Settings app was not found");
        return;
    };
    let mut cmd = std::process::Command::new(exe);
    if let Some(p) = page {
        cmd.args(["--page", p]);
    }
    if cmd.spawn().is_err() {
        t3a_paths::log_error("switch icon: could not start the Settings app");
    }
}
