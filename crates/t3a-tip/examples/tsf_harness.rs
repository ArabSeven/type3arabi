//! End-to-end smoke test of the TIP inside a real TSF host, without registering anything.
//!
//! Creates a window with a TSF-enabled RichEdit control, activates a thread manager, activates
//! `TextService` on it in-process, feeds key events through the TIP's key sink, and prints the
//! control's text. Exit code 0 = every scenario produced the expected text and nothing crashed.
//!
//!   cargo run -p t3a-tip --example tsf_harness --target x86_64-pc-windows-msvc
//!
//! Quiet by default: the host window is transparent, never activated and not on the taskbar, and the
//! candidate popup is made transparent after a warm-up word, so a run does not disturb the desktop
//! (it still needs a desktop session). `T3A_HARNESS_VISIBLE=1` shows everything, as before.

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    // A copy of this exe stands in for the Settings app (see `run`): when the popup's Settings
    // button starts it, it only leaves a marker for the harness and exits.
    let exe = std::env::current_exe().unwrap_or_default();
    if exe
        .file_name()
        .is_some_and(|n| n == "Type3arabi Settings.exe")
    {
        if let Some(dir) = std::env::var_os("LOCALAPPDATA") {
            let args: Vec<String> = std::env::args().skip(1).collect();
            let _ = std::fs::write(harness::settings_marker(dir.as_ref()), args.join(" "));
        }
        return;
    }
    std::process::exit(harness::run());
}

#[cfg(windows)]
mod harness {
    use t3a_tip::service::TextService;
    use windows::core::{w, Interface, PCWSTR};
    use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::System::LibraryLoader::LoadLibraryW;
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        ActivateKeyboardLayout, GetFocus, GetKeyboardLayout, GetKeyboardLayoutList,
        GetKeyboardState, MapVirtualKeyW, SetFocus, SetKeyboardState,
        ACTIVATE_KEYBOARD_LAYOUT_FLAGS, HKL, MAPVK_VK_TO_VSC,
    };
    use windows::Win32::UI::TextServices::{
        CLSID_TF_ThreadMgr, ITfContext, ITfKeyEventSink, ITfLangBarItemButton, ITfLangBarItemMgr,
        ITfTextInputProcessor, ITfThreadMgr, GUID_LBI_INPUTMODE, TF_LANGBARITEMINFO,
        TF_LBI_CLK_LEFT, TF_LBI_CLK_RIGHT, TF_LBI_STYLE_SHOWNINTRAY,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetAncestor, GetWindowTextLengthW,
        GetWindowTextW, PeekMessageW, RegisterClassW, SendMessageW, SetForegroundWindow,
        SetWindowTextW, ShowWindow, TranslateMessage, GA_ROOT, MSG, PM_REMOVE, SW_SHOW,
        WINDOW_EX_STYLE, WNDCLASSW, WS_CHILD, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        DestroyIcon, EndMenu, GetMenuItemCount, GetMenuState, GetMenuStringW, GetSubMenu,
        KillTimer, SetTimer, HMENU, MF_BYPOSITION, MF_CHECKED, MF_GRAYED, MN_GETHMENU,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowExW, GetClientRect, GetWindowThreadProcessId, WM_LBUTTONDOWN, WM_LBUTTONUP,
        WM_MOUSEWHEEL,
    };

    const EM_SETEDITSTYLE: u32 = 0x0400 + 204;
    const SES_USECTF: usize = 0x0001_0000;
    const ES_MULTILINE: u32 = 0x0004;

    unsafe extern "system" fn wndproc(
        h: HWND,
        m: u32,
        w: WPARAM,
        l: LPARAM,
    ) -> windows::Win32::Foundation::LRESULT {
        DefWindowProcW(h, m, w, l)
    }

    fn pump() {
        unsafe {
            let mut msg = MSG::default();
            for _ in 0..200 {
                if !PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    break;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    fn text(edit: HWND) -> String {
        unsafe {
            let n = GetWindowTextLengthW(edit) as usize;
            let mut buf = vec![0u16; n + 1];
            let got = GetWindowTextW(edit, &mut buf) as usize;
            String::from_utf16_lossy(&buf[..got])
        }
    }

    /// Virtual key + lParam for a key down.
    fn key(vk: u16) -> (WPARAM, LPARAM) {
        let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as isize;
        (WPARAM(vk as usize), LPARAM(1 | (scan << 16)))
    }

    fn vk_for(c: char) -> u16 {
        match c {
            'a'..='z' => c.to_ascii_uppercase() as u16,
            'A'..='Z' => c as u16, // typed with Shift held (type_keys)
            '\'' => 0xDE,          // VK_OEM_7 on US-style layouts
            '0'..='9' => c as u16,
            ' ' => 0x20,
            '\n' => 0x0D,
            '\x08' => 0x08,
            '\x1B' => 0x1B,
            ',' => 0xBC,
            '\t' => 0x09,
            '\u{E006}' => 0x28, // VK_DOWN
            _ => panic!("no vk for {c:?}"),
        }
    }

    // Pseudo-keys for scenarios (Private Use Area characters):
    const CLICK_ROW_1: char = '\u{E001}'; // click the 2nd candidate row
    const WHEEL_DOWN: char = '\u{E002}'; // mouse wheel down over the list
    const SHIFT_SPACE: char = '\u{E003}'; // Shift+Space
    const CLICK_CLEAR_ALL: char = '\u{E004}'; // tashkeel editor: "clear all" button
    const CLICK_DAMMA: char = '\u{E005}'; // tashkeel editor: 2nd palette cell (damma)
    const CLICK_SETTINGS: char = '\u{E007}'; // the Settings tab in the list header's left corner

    // The host changes things behind the TIP's back (chat apps, browsers, autocorrect):
    const HOST_CLEAR: char = '\u{E008}'; // the app replaces its text (SetWindowText) mid-word
    const FOCUS_AWAY: char = '\u{E009}'; // focus leaves the field and comes back

    // The input-indicator (tray) button (docs/02 §10, docs/05 §6), driven as Windows drives it:
    const TRAY_CLICK: char = '\u{E00A}'; // left click (on A: back to Arabic; on ع: check_click_hands_off)
    const TRAY_LATIN: char = '\u{E00B}'; // menu: Latin
    const TRAY_ARABIC: char = '\u{E00C}'; // menu: Arabic
    const TRAY_ALLAH_PLAIN: char = '\u{E00D}'; // menu: Diacritics > الله (writes config.toml)
    const TRAY_ALLAH_SHADDA: char = '\u{E00E}'; // menu: Diacritics > اللّه (back to the default)

    thread_local! {
        /// The RichEdit under test (for HOST_CLEAR / FOCUS_AWAY).
        static EDIT: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
        /// The thread manager (for the tray pseudo-keys).
        static TM: std::cell::RefCell<Option<ITfThreadMgr>> = const { std::cell::RefCell::new(None) };
    }
    /// `SetWindowLongPtrW` takes a LONG_PTR: i32 on x86, isize on x64.
    #[cfg(target_pointer_width = "64")]
    type LongPtr = isize;
    #[cfg(target_pointer_width = "32")]
    type LongPtr = i32;

    fn visible() -> bool {
        std::env::var_os("T3A_HARNESS_VISIBLE").is_some()
    }

    /// Quiet mode: make our own popup fully transparent (it is non-activating already), so
    /// scenarios do not flash windows on the user's screen. Messages still reach it.
    fn hide_popup() {
        if visible() {
            return;
        }
        use windows::Win32::UI::WindowsAndMessaging::{
            GetWindowLongPtrW, SetLayeredWindowAttributes, SetWindowLongPtrW, GWL_EXSTYLE,
            LWA_ALPHA, WS_EX_LAYERED,
        };
        if let Some(h) = popup() {
            unsafe {
                let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
                let _ = SetWindowLongPtrW(h, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as LongPtr);
                let _ = SetLayeredWindowAttributes(
                    h,
                    windows::Win32::Foundation::COLORREF(0),
                    0,
                    LWA_ALPHA,
                );
            }
        }
    }

    /// File the stand-in Settings app writes when it is started.
    pub fn settings_marker(local_app_data: &std::path::Path) -> std::path::PathBuf {
        local_app_data.join("Type3arabi").join("settings-opened")
    }

    /// Our own popup: another process (e.g. an app using the installed Type3arabi) may have a
    /// window of the same class, so match the owning process too.
    fn popup() -> Option<HWND> {
        unsafe {
            let me = std::process::id();
            let mut after: Option<HWND> = None;
            loop {
                let h = FindWindowExW(
                    None,
                    after,
                    w!("Type3arabi_CandidateWindow"),
                    PCWSTR::null(),
                )
                .ok()?;
                let mut pid = 0u32;
                GetWindowThreadProcessId(h, Some(&mut pid));
                if pid == me {
                    return Some(h);
                }
                after = Some(h);
            }
        }
    }

    /// Send a mouse message to the popup at client coordinates computed from its painted layout.
    fn mouse(msg: u32, wparam: usize, at: impl Fn(i32, i32, f32) -> (i32, i32)) -> bool {
        let Some(h) = popup() else {
            println!("  popup window not found");
            return false;
        };
        unsafe {
            let mut rc = RECT::default();
            let _ = GetClientRect(h, &mut rc);
            let scale = GetDpiForWindow(h).max(96) as f32 / 96.0;
            let (x, y) = at(rc.right, rc.bottom, scale);
            let lp = LPARAM((((y as u32 & 0xFFFF) << 16) | (x as u32 & 0xFFFF)) as isize);
            SendMessageW(h, msg, Some(WPARAM(wparam)), Some(lp));
            if msg == WM_LBUTTONDOWN {
                SendMessageW(h, WM_LBUTTONUP, Some(WPARAM(0)), Some(lp));
            }
        }
        pump();
        true
    }

    /// The TIP's input-indicator button, found the way Windows finds it: by GUID_LBI_INPUTMODE.
    fn tray_button(tm: &ITfThreadMgr) -> Option<ITfLangBarItemButton> {
        unsafe {
            let mgr: ITfLangBarItemMgr = tm.cast().ok()?;
            mgr.GetItem(&GUID_LBI_INPUTMODE).ok()?.cast().ok()
        }
    }

    /// One item of the open right-click menu: (text, checked, grayed, submenu item count).
    type MenuLine = (String, bool, bool, i32);
    static MENU_SEEN: std::sync::Mutex<Vec<MenuLine>> = std::sync::Mutex::new(Vec::new());

    /// Timer callback running inside the menu's modal loop: record the items, then close the menu.
    unsafe extern "system" fn read_and_close_menu(_: HWND, _: u32, id: usize, _: u32) {
        let _ = KillTimer(None, id);
        let me = std::process::id();
        let mut after: Option<HWND> = None;
        while let Ok(h) = FindWindowExW(None, after, w!("#32768"), PCWSTR::null()) {
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if pid == me {
                let menu = HMENU(SendMessageW(h, MN_GETHMENU, None, None).0 as *mut _);
                let mut seen = MENU_SEEN.lock().unwrap();
                for i in 0..GetMenuItemCount(Some(menu)).max(0) {
                    let mut buf = [0u16; 128];
                    let n = GetMenuStringW(menu, i as u32, Some(&mut buf), MF_BYPOSITION) as usize;
                    let state = GetMenuState(menu, i as u32, MF_BYPOSITION);
                    let sub = GetSubMenu(menu, i);
                    let sub_n = if sub.is_invalid() {
                        0
                    } else {
                        GetMenuItemCount(Some(sub))
                    };
                    seen.push((
                        String::from_utf16_lossy(&buf[..n]),
                        state & MF_CHECKED.0 != 0,
                        state & MF_GRAYED.0 != 0,
                        sub_n,
                    ));
                }
                break;
            }
            after = Some(h);
        }
        // T3A_MENU_HOLD_MS keeps the menu open (for a screenshot) before closing it.
        if let Some(ms) = std::env::var("T3A_MENU_HOLD_MS")
            .ok()
            .and_then(|v| v.parse().ok())
        {
            std::thread::sleep(std::time::Duration::from_millis(ms));
        }
        let _ = EndMenu();
    }

    /// Right click: the real menu opens with the mode radios, four submenus, Typing shortcuts…,
    /// Settings… and Hide, then closes cleanly.
    fn check_tray_menu(tm: &ITfThreadMgr) -> Result<(), String> {
        let b = tray_button(tm).ok_or("no tray button")?;
        MENU_SEEN.lock().unwrap().clear();
        unsafe {
            SetTimer(None, 0, 300, Some(read_and_close_menu));
            let area = RECT {
                left: 600,
                top: 400,
                right: 624,
                bottom: 424,
            };
            b.OnClick(TF_LBI_CLK_RIGHT, POINT { x: 612, y: 400 }, &area)
                .map_err(|e| format!("OnClick(right): {e}"))?;
        }
        pump();
        let seen = MENU_SEEN.lock().unwrap().clone();
        println!("  tray menu: {seen:?}");
        // 0 Arabic, 1 Latin letters, 2 Latin keyboard (Windows), 3 sep,
        // 4-7 Dialect/Typing/Diacritics/Learning, 8 sep, 9 Typing shortcuts…, 10 Settings…, 11 sep,
        // 12 Hide this icon.
        let subs: Vec<i32> = seen.iter().map(|l| l.3).collect();
        let ok = seen.len() == 13
            && seen[0].1
            && !seen[1].1
            && !seen[2].1
            && seen[2].0.starts_with("Latin keyboard (Windows)")
            && subs == [0, 0, 0, 0, 7, 5, 7, 2, 0, 0, 0, 0, 0]
            && !seen[4].2
            && !seen[10].2
            && !seen[12].2;
        if ok {
            Ok(())
        } else {
            Err("unexpected menu items".into())
        }
    }

    /// Checks of the tray button itself (docs/02 §10). Returns a failure message.
    fn check_tray(tm: &ITfThreadMgr) -> Result<(), String> {
        let b = tray_button(tm).ok_or("no GUID_LBI_INPUTMODE item")?;
        unsafe {
            let mut info = TF_LANGBARITEMINFO::default();
            b.GetInfo(&mut info).map_err(|e| format!("GetInfo: {e}"))?;
            if info.guidItem != GUID_LBI_INPUTMODE || info.dwStyle & TF_LBI_STYLE_SHOWNINTRAY == 0 {
                return Err("GetInfo: wrong item/style".into());
            }
            let icon = b.GetIcon().map_err(|e| format!("GetIcon: {e}"))?;
            if icon.is_invalid() {
                return Err("GetIcon: no icon".into());
            }
            let _ = DestroyIcon(icon); // the caller owns it
            let tip = b.GetTooltipString().map_err(|e| format!("tooltip: {e}"))?;
            println!("  tray tooltip: {tip}");
            let tip = tip.to_string();
            if !(tip.contains("Arabic") || tip.contains("عربي"))
                || !tip.contains("Ctrl+Space")
                || !tip.contains("Click: Latin keyboard")
            {
                return Err(format!("tooltip: {tip}"));
            }
        }
        Ok(())
    }

    /// "Typing shortcuts…" starts Settings on that page; "Hide this icon" removes the button and
    /// writes `tray_icon = false`; turning it back on in config.toml brings it back at the next word.
    /// The mode is shared (docs/02 §10): a second "app" (another TSF thread with its own Type3arabi
    /// instance) follows a click on this thread's tray button, and back. This is the taskbar case:
    /// the click may run in another thread than the field being typed in.
    fn check_shared_mode(tm: &ITfThreadMgr) -> Result<(), String> {
        use std::sync::mpsc;
        let (to_b, from_a) = mpsc::channel::<()>();
        let (to_a, from_b) = mpsc::channel::<Result<String, String>>();
        let b = std::thread::spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let run = || -> Result<(), String> {
                let tm: ITfThreadMgr =
                    CoCreateInstance(&CLSID_TF_ThreadMgr, None, CLSCTX_INPROC_SERVER)
                        .map_err(|e| format!("B thread mgr: {e}"))?;
                let tid = tm.Activate().map_err(|e| format!("B activate: {e}"))?;
                let tip: ITfTextInputProcessor = TextService::new().expect("service").into();
                tip.Activate(&tm, tid).map_err(|e| format!("B tip: {e}"))?;
                let tooltip = |tm: &ITfThreadMgr| {
                    tray_button(tm)
                        .and_then(|b| b.GetTooltipString().ok())
                        .map(|t| t.to_string())
                        .unwrap_or_default()
                };
                let _ = to_a.send(Ok(tooltip(&tm)));
                for _ in 0..2 {
                    // Wait for A's click, pumping like a UI thread, then report B's mode.
                    loop {
                        pump();
                        if from_a.try_recv().is_ok() {
                            break;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                    for _ in 0..30 {
                        pump();
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                    let _ = to_a.send(Ok(tooltip(&tm)));
                }
                let _ = tip.Deactivate();
                let _ = tm.Deactivate();
                Ok(())
            };
            if let Err(e) = run() {
                let _ = to_a.send(Err(e));
            }
        });
        let recv = || {
            let t0 = std::time::Instant::now();
            loop {
                pump();
                if let Ok(r) = from_b.try_recv() {
                    return r;
                }
                if t0.elapsed() > std::time::Duration::from_secs(10) {
                    return Err("B did not answer".into());
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        };
        let start = recv()?;
        let button = tray_button(tm).ok_or("no tray button")?;
        let mut seen = vec![start];
        // Latin letters, then Arabic, from the menu (a left click on ع hands the app to Windows'
        // Latin keyboard instead: check_click_hands_off).
        for cmd in [2, 1] {
            unsafe { button.OnMenuSelect(cmd) }.map_err(|e| format!("menu {cmd}: {e}"))?;
            pump();
            let _ = to_b.send(());
            seen.push(recv()?);
        }
        let _ = b.join();
        println!("  shared mode, the other app's tooltip: {seen:?}");
        let latin = |t: &str| t.contains("Latin letters (A)") || t.contains("حروف لاتينية (A)");
        if latin(&seen[0]) || !latin(&seen[1]) || latin(&seen[2]) {
            return Err("the other app did not follow the click".into());
        }
        Ok(())
    }

    /// Regression (Owner 2026-12-04): a left click on ع must switch this app to Windows' own Latin
    /// keyboard (English first), so direction and caret follow; a click on A comes back to Arabic.
    /// Runs last: it changes this thread's keyboard layout (restored after).
    fn check_click_hands_off(tm: &ITfThreadMgr) -> Result<(), String> {
        let button = tray_button(tm).ok_or("no tray button")?;
        let lang = || unsafe { GetKeyboardLayout(0) }.0 as usize & 0xFFFF;
        let before = unsafe { GetKeyboardLayout(0) };
        let mut list = [HKL::default(); 64];
        let n = unsafe { GetKeyboardLayoutList(Some(&mut list)) } as usize;
        let english = list[..n].iter().any(|h| h.0 as usize & 0x3FF == 0x09);
        // Start from an Arabic keyboard, as in a real app running Type3arabi.
        let Some(arabic) = list[..n]
            .iter()
            .copied()
            .find(|h| h.0 as usize & 0x3FF == 0x01)
        else {
            println!("  no Arabic keyboard loaded in this session: hand-off not checked");
            return Ok(());
        };
        let _ = unsafe { ActivateKeyboardLayout(arabic, ACTIVATE_KEYBOARD_LAYOUT_FLAGS(0)) };
        let tooltip = || {
            unsafe { button.GetTooltipString() }
                .map(|t| t.to_string())
                .unwrap_or_default()
        };
        // From Latin letters (A), a click comes back to Arabic inside Type3arabi.
        unsafe { button.OnMenuSelect(2) }.map_err(|e| format!("menu Latin: {e}"))?;
        unsafe { button.OnClick(TF_LBI_CLK_LEFT, POINT { x: 0, y: 0 }, &RECT::default()) }
            .map_err(|e| format!("click on A: {e}"))?;
        pump();
        if !tooltip().contains("Arabic (ع)") {
            return Err(format!(
                "a click on A did not come back to Arabic: {}",
                tooltip()
            ));
        }
        // From Arabic (ع), a click hands the app to the Windows Latin keyboard.
        unsafe { button.OnClick(TF_LBI_CLK_LEFT, POINT { x: 0, y: 0 }, &RECT::default()) }
            .map_err(|e| format!("click on ع: {e}"))?;
        for _ in 0..20 {
            pump();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let after = lang();
        println!(
            "  click on ع: keyboard {:04X} -> {after:04X}",
            arabic.0 as usize & 0xFFFF
        );
        let _ = unsafe { ActivateKeyboardLayout(before, ACTIVATE_KEYBOARD_LAYOUT_FLAGS(0)) };
        if after & 0x3FF == 0x01 {
            return Err("the app is still on an Arabic keyboard".into());
        }
        if english && after & 0x3FF != 0x09 {
            return Err(format!("not English although it is installed: {after:04X}"));
        }
        Ok(())
    }

    fn check_tray_settings_and_hide(
        tm: &ITfThreadMgr,
        sink: &ITfKeyEventSink,
        ctx: &ITfContext,
    ) -> Result<(), String> {
        let local = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default());
        let marker = settings_marker(&local);
        let _ = std::fs::remove_file(&marker);
        let b = tray_button(tm).ok_or("no tray button")?;
        unsafe { b.OnMenuSelect(50) }.map_err(|e| format!("Typing shortcuts…: {e}"))?;
        let args = (0..250)
            .find_map(|_| {
                pump();
                std::thread::sleep(std::time::Duration::from_millis(20));
                std::fs::read_to_string(&marker).ok()
            })
            .ok_or("Settings was not started")?;
        println!("  tray: Settings started with {args:?}");
        if args.trim() != "--page shortcuts" {
            return Err(format!("Settings arguments {args:?}"));
        }
        unsafe { b.OnMenuSelect(60) }.map_err(|e| format!("Hide: {e}"))?;
        pump();
        if tray_button(tm).is_some() {
            return Err("button still there after Hide".into());
        }
        let cfg = local.join("Type3arabi").join("config.toml");
        let text = std::fs::read_to_string(&cfg).map_err(|e| format!("config: {e}"))?;
        if !text.contains("tray_icon = false") {
            return Err("Hide did not write tray_icon = false".into());
        }
        // As Settings would: the switch back on (a later mtime), then the next word picks it up.
        std::thread::sleep(std::time::Duration::from_millis(50));
        let _ = std::fs::write(&cfg, text.replace("tray_icon = false", "tray_icon = true"));
        type_keys(sink, ctx, "ma\x1B");
        if tray_button(tm).is_none() {
            return Err("button not back after tray_icon = true".into());
        }
        Ok(())
    }

    fn type_keys(sink: &ITfKeyEventSink, ctx: &ITfContext, keys: &str) -> bool {
        for c in keys.chars() {
            let px = |v: f32, s: f32| (v * s).round() as i32;
            match c {
                TRAY_CLICK | TRAY_LATIN | TRAY_ARABIC | TRAY_ALLAH_PLAIN | TRAY_ALLAH_SHADDA => {
                    let Some(b) = TM.with(|t| t.borrow().as_ref().and_then(tray_button)) else {
                        println!("  tray button not found");
                        return false;
                    };
                    let r = unsafe {
                        match c {
                            TRAY_CLICK => {
                                b.OnClick(TF_LBI_CLK_LEFT, POINT { x: 0, y: 0 }, &RECT::default())
                            }
                            TRAY_LATIN => b.OnMenuSelect(2),
                            TRAY_ARABIC => b.OnMenuSelect(1),
                            TRAY_ALLAH_PLAIN => b.OnMenuSelect(33),
                            _ => b.OnMenuSelect(30),
                        }
                    };
                    if r.is_err() {
                        println!("  tray call failed: {r:?}");
                        return false;
                    }
                    pump();
                    continue;
                }
                CLICK_ROW_1 => {
                    // header 22 + one row of 34, then the middle of the 2nd row
                    if !mouse(WM_LBUTTONDOWN, 0x1, |w, _, s| {
                        (w / 2, px(22.0 + 34.0 + 17.0, s))
                    }) {
                        return false;
                    }
                    continue;
                }
                WHEEL_DOWN => {
                    let delta = (-120i16 as u16 as usize) << 16;
                    if !mouse(WM_MOUSEWHEEL, delta, |w, _, s| (w / 2, px(40.0, s))) {
                        return false;
                    }
                    continue;
                }
                CLICK_CLEAR_ALL => {
                    if !mouse(WM_LBUTTONDOWN, 0x1, |_, _, s| (px(24.0, s), px(20.0, s))) {
                        return false;
                    }
                    continue;
                }
                CLICK_SETTINGS => {
                    let marker = settings_marker(&std::path::PathBuf::from(
                        std::env::var_os("LOCALAPPDATA").unwrap_or_default(),
                    ));
                    let _ = std::fs::remove_file(&marker);
                    let focus = unsafe { GetFocus() };
                    // tab: x 6..36, y 0..19 at 96 DPI
                    if !mouse(WM_LBUTTONDOWN, 0x1, |_, _, s| (px(21.0, s), px(9.0, s))) {
                        return false;
                    }
                    // Keep pumping like a real app's UI thread (ShellExecute finishes on it).
                    let t0 = std::time::Instant::now();
                    let started = (0..500).any(|_| {
                        pump();
                        std::thread::sleep(std::time::Duration::from_millis(20));
                        marker.exists()
                    });
                    println!(
                        "  settings stand-in started: {started} after {:?}",
                        t0.elapsed()
                    );
                    if !started {
                        println!("  Settings app was not started by the popup's Settings button");
                        return false;
                    }
                    // The new window took the focus (the word was finalized, as on any focus
                    // change); give it back to the test control for the next scenarios.
                    // Quiet mode: the harness is never the active window, so the stand-in cannot
                    // take the focus from it; move the focus off the field ourselves, as the real
                    // Settings window does.
                    unsafe {
                        if !visible() {
                            let _ = SetFocus(Some(GetAncestor(focus, GA_ROOT)));
                            for _ in 0..10 {
                                pump();
                                std::thread::sleep(std::time::Duration::from_millis(10));
                            }
                        }
                        if visible() {
                            let _ = SetForegroundWindow(GetAncestor(focus, GA_ROOT));
                        }
                        let _ = SetFocus(Some(focus));
                    }
                    // Let the activation/focus messages settle before the next scenario types.
                    for _ in 0..25 {
                        pump();
                        std::thread::sleep(std::time::Duration::from_millis(20));
                    }
                    continue;
                }
                HOST_CLEAR => {
                    let edit = HWND(EDIT.with(|e| e.get()) as *mut _);
                    unsafe {
                        let _ = SetWindowTextW(edit, w!(""));
                    }
                    pump();
                    continue;
                }
                FOCUS_AWAY => {
                    let edit = HWND(EDIT.with(|e| e.get()) as *mut _);
                    unsafe {
                        let _ = SetFocus(Some(GetAncestor(edit, GA_ROOT)));
                        pump();
                        let _ = SetFocus(Some(edit));
                    }
                    pump();
                    continue;
                }
                CLICK_DAMMA => {
                    // palette cells run right-to-left: cell 1 is the second from the right edge
                    let ok = mouse(WM_LBUTTONDOWN, 0x1, |w, _, s| {
                        let pad = px(12.0, s);
                        let gap = px(4.0, s);
                        let cell = (w - 2 * pad - 9 * gap) / 10;
                        (
                            w - pad - cell - gap - cell / 2,
                            px(40.0 + 84.0 + 30.0, s) + 1,
                        )
                    });
                    if !ok {
                        return false;
                    }
                    continue;
                }
                _ => {}
            }
            // Shift+Space, and capital letters typed as real keys with Shift held (Oscar 2026-12-02).
            let shift = c == SHIFT_SPACE || c.is_ascii_uppercase();
            let (w, l) = key(if c == SHIFT_SPACE { 0x20 } else { vk_for(c) });
            let mut saved = [0u8; 256];
            if shift {
                unsafe {
                    let _ = GetKeyboardState(&mut saved);
                    let mut st = saved;
                    st[0x10] = 0x80; // VK_SHIFT down
                    st[0xA0] = 0x80; // VK_LSHIFT
                    let _ = SetKeyboardState(&st);
                }
            }
            let trace = std::env::var_os("T3A_TRACE").is_some();
            unsafe {
                if trace {
                    eprintln!("  test {c:?}");
                }
                let test = sink.OnTestKeyDown(ctx, w, l);
                if trace {
                    eprintln!("  down {c:?}");
                }
                let down = sink.OnKeyDown(ctx, w, l);
                if trace {
                    let old =
                        windows::Win32::System::LibraryLoader::GetModuleHandleW(w!("t3a_tip.dll"))
                            .is_ok();
                    eprintln!("  pump {c:?} (registered t3a_tip.dll loaded: {old})");
                }
                pump();
                let up_l = LPARAM(l.0 | (0xC000_0000u32 as i32 as isize));
                let _ = sink.OnTestKeyUp(ctx, w, up_l);
                let _ = sink.OnKeyUp(ctx, w, up_l);
                if test.is_err() || down.is_err() {
                    println!("  key {c:?}: sink returned an error");
                    return false;
                }
            }
            if shift {
                unsafe {
                    let _ = SetKeyboardState(&saved);
                }
            }
            pump();
        }
        true
    }

    /// The TIP's config inside the harness sandbox. Learning off: scenarios must not depend on each
    /// other's commits (sticky choices). Fixed dialect: with `auto`, earlier scenarios would shift the
    /// dialect estimate and reorder later lists.
    /// Typing shortcuts (docs/03 §6.7): presets (x = ش, greetings), the user's own letter shortcut
    /// over x (x = خ wins) and own word shortcuts. No other scenario types x, ya5, mbrk or a greeting.
    const HARNESS_CONFIG: &str = "[learning]\nenabled = false\n\n[dialect]\nprofile = \"LEV\"\n\n\
        [shortcuts]\npresets = [\"x-sheen\", \"greetings\"]\nletters = [\"x=خ\"]\n\
        words = [\"ya5=يا أخي\", \"mbrk=مبروك\"]\n";

    /// Text of the 2nd candidate for `word` under HARNESS_CONFIG, as the TIP would commit it.
    fn second_candidate(word: &str, dat: &std::path::Path) -> String {
        let engine = match t3a_data::DataFile::open(dat) {
            Ok(file) => {
                let file: &'static t3a_data::DataFile = Box::leak(Box::new(file));
                t3a_engine::Engine::new(file.view().expect("data view")).expect("engine")
            }
            Err(_) => t3a_engine::Engine::builtin(),
        };
        let settings = t3a_engine::Config::parse(HARNESS_CONFIG)
            .0
            .to_engine_settings();
        let mut s = t3a_engine::session::Session::new(&engine, settings);
        for ch in word.chars() {
            s.push(
                t3a_engine::normalize::InputChar::new(ch),
                &t3a_engine::NoUser,
            );
        }
        s.candidates()
            .items
            .get(1)
            .map(|c| c.text.clone())
            .unwrap_or_default()
    }

    unsafe extern "system" fn on_exception(
        info: *mut windows::Win32::System::Diagnostics::Debug::EXCEPTION_POINTERS,
    ) -> i32 {
        let rec = &*(*info).ExceptionRecord;
        let code = rec.ExceptionCode.0 as u32;
        // Only real faults (access violation, stack overflow, heap corruption…), not C++/RPC noise.
        if matches!(code, 0xC0000005 | 0xC00000FD | 0xC0000374 | 0xC0000409) {
            eprintln!(
                "EXCEPTION {code:#010X} at {:?}
{}",
                rec.ExceptionAddress,
                std::backtrace::Backtrace::force_capture()
            );
        }
        0 // EXCEPTION_CONTINUE_SEARCH
    }

    pub fn run() -> i32 {
        // Use this checkout's data build: the TIP looks for type3arabi.dat next to its module (here,
        // this exe) before the installed copy.
        let repo_dat =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/type3arabi.dat");
        if let Some(dir) = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        {
            if repo_dat.exists() {
                let _ = std::fs::copy(&repo_dat, dir.join("type3arabi.dat"));
            }
        }
        // Never touch the real user's learning store: point %LOCALAPPDATA% at a fresh temp dir.
        let sandbox = std::env::temp_dir().join(format!("t3a-harness-{}", std::process::id()));
        let _ = std::fs::create_dir_all(sandbox.join("Type3arabi"));
        // Learning off: scenarios must not depend on each other's commits (sticky choices).
        let _ = std::fs::write(
            sandbox.join("Type3arabi").join("config.toml"),
            HARNESS_CONFIG,
        );
        std::env::set_var("LOCALAPPDATA", &sandbox);
        // Never switch the signed-in user's real Arabic/Latin mode (a per-process shared-mode compartment).
        std::env::set_var("T3A_MODE_ISOLATE", "1");
        // The TIP starts "Type3arabi Settings.exe" found next to its module (here, this exe).
        let stand_in = std::env::current_exe()
            .map(|p| p.with_file_name("Type3arabi Settings.exe"))
            .unwrap_or_default();
        let _ = std::fs::copy(std::env::current_exe().unwrap_or_default(), &stand_in);
        let code = run_in_sandbox();
        let _ = std::fs::remove_dir_all(&sandbox);
        code
    }

    fn run_in_sandbox() -> i32 {
        unsafe {
            if std::env::var_os("T3A_TRACE").is_some() {
                windows::Win32::System::Diagnostics::Debug::AddVectoredExceptionHandler(
                    1,
                    Some(on_exception),
                );
            }
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let _ = LoadLibraryW(w!("msftedit.dll"));

            let class = w!("T3aHarness");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                lpszClassName: class,
                ..Default::default()
            };
            RegisterClassW(&wc);
            use windows::Win32::UI::WindowsAndMessaging::{
                SetLayeredWindowAttributes, LWA_ALPHA, SW_SHOWNOACTIVATE, WS_EX_LAYERED,
                WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
            };
            let quiet_ex = if visible() {
                WINDOW_EX_STYLE(0)
            } else {
                WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW
            };
            let top = CreateWindowExW(
                quiet_ex,
                class,
                w!("Type3arabi TSF harness"),
                WS_OVERLAPPEDWINDOW
                    | if visible() {
                        WS_VISIBLE
                    } else {
                        Default::default()
                    },
                100,
                100,
                600,
                300,
                None,
                None,
                None,
                None,
            )
            .expect("top window");
            if visible() {
                let _ = ShowWindow(top, SW_SHOW);
            } else {
                // Fully transparent and never activated: nothing to see, no focus taken.
                let _ = SetLayeredWindowAttributes(
                    top,
                    windows::Win32::Foundation::COLORREF(0),
                    0,
                    LWA_ALPHA,
                );
                let _ = ShowWindow(top, SW_SHOWNOACTIVATE);
            }

            let tm: ITfThreadMgr =
                CoCreateInstance(&CLSID_TF_ThreadMgr, None, CLSCTX_INPROC_SERVER)
                    .expect("thread mgr");
            let tid = tm.Activate().expect("activate thread mgr");

            let edit = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("RICHEDIT50W"),
                PCWSTR::null(),
                windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(
                    WS_CHILD.0 | WS_VISIBLE.0 | ES_MULTILINE,
                ),
                10,
                10,
                560,
                240,
                Some(top),
                None,
                None,
                None,
            )
            .expect("richedit");
            SendMessageW(
                edit,
                EM_SETEDITSTYLE,
                Some(WPARAM(SES_USECTF)),
                Some(LPARAM(SES_USECTF as isize)),
            );
            EDIT.with(|e| e.set(edit.0 as isize));
            let _ = SetFocus(Some(edit));
            pump();

            let Some(ctx) = tm.GetFocus().ok().and_then(|dm| dm.GetTop().ok()) else {
                println!("FAIL: RichEdit did not expose a TSF context");
                return 2;
            };

            let tip: ITfTextInputProcessor = TextService::new().expect("service").into();
            if let Err(e) = tip.Activate(&tm, tid) {
                println!("FAIL: Activate: {e}");
                return 3;
            }
            let sink: ITfKeyEventSink = tip.cast().expect("key sink");
            TM.with(|t| *t.borrow_mut() = Some(tm.clone()));
            // The input-indicator (tray) button, as Windows sees it.
            if let Err(e) = check_tray(&tm).and_then(|_| check_tray_menu(&tm)) {
                println!("FAIL: tray button: {e}");
                return 7;
            }
            // Windows' keyboard options open our Settings through ITfFnConfigure (not called here:
            // it would start the Settings app).
            match tip
                .cast::<windows::Win32::UI::TextServices::ITfFnConfigure>()
                .and_then(|f| f.GetDisplayName())
            {
                Ok(name) if name == "Type3arabi Settings" => {}
                other => {
                    println!("FAIL: ITfFnConfigure: {other:?}");
                    return 4;
                }
            }

            // The 2nd row depends on the data build (e.g. مرحبة vs مرحبه), not on the UI under test:
            // ask the engine for it, with the same data file and default settings as the TIP.
            let dat = std::env::current_exe()
                .map(|p| p.with_file_name("type3arabi.dat"))
                .unwrap_or_default();
            let row2 = second_candidate("mar7aba", &dat) + " ";
            // (typed keys, expected text). "\x08" = Backspace, "\x1B" = Esc, "\n" = Enter.
            let scenarios: &[(&str, &str)] = &[
                ("mar7aba ", "مرحباً "), // U+0645 U+0631 U+062D U+0628 U+0627 U+064B
                ("shukran ", "شكراً "),  // U+0634 U+0643 U+0631 U+0627 U+064B
                ("allah ", "اللّه "),    // U+0627 U+0644 U+0644 U+0651 U+0647
                // Tray button (docs/05 §6): the menu's Latin letters item (letters go in as typed),
                // then a click on A back to Arabic; the menu's Arabic item does the same; a style
                // chosen in the menu applies from the next word (and is set back).
                ("\u{E00B}hello\u{E00A}mar7aba ", "helloمرحباً "),
                ("\u{E00B}hello\u{E00C}shukran ", "helloشكراً "), // U+0634 U+0643 U+0631 U+0627 U+064B
                ("\u{E00D}allah \u{E00E}allah ", "الله اللّه "), // U+0627 U+0644 U+0644 U+0647 / +U+0651
                // Real keys as Oscar typed them (2026-12-02): Shift for the emphatic capitals, the
                // apostrophe key for 7' / d' (docs/03 §3 step 2a; is_token_char keeps ').
                ("7'abar ", "خبر "), // U+062E U+0628 U+0631
                ("Sout ", "صوت "),   // U+0635 U+0648 U+062A
                ("d'aif ", "ضيف "),  // U+0636 U+064A U+0641
                ("Talab ", "طلب "),  // U+0637 U+0644 U+0628
                // Typing shortcuts from config.toml: the user's letter beats the preset; a word.
                ("xaled ", "خالد "),       // U+062E U+0627 U+0644 U+062F
                ("ya5 ", "يا أخي "),       // U+064A U+0627 U+0020 U+0623 U+062E U+064A
                ("msk ", "مساء الخير "), // greetings preset: U+0645 U+0633 U+0627 U+0621 U+0020 U+0627 U+0644 U+062E U+064A U+0631
                ("w3s ", "وعليكم السلام "), // greetings preset, a digit inside
                ("mbrk ", "مبروك "),     // own word: U+0645 U+0628 U+0631 U+0648 U+0643
                ("mar7\x08\x08\x08\x08", ""),
                ("hello\x1B", "hello"),
                ("3arabi\n", "عربي"), // U+0639 U+0631 U+0628 U+064A
                ("kifak,", "كيفك،"),
                // Re-edit: Backspace right after a commit reopens the word as a composition;
                // Esc then commits the Latin buffer in its place.
                ("mar7aba\n\x08\x1B", "mar7aba"),
                // Tab opens the tashkeel editor; 'a' puts fatha on the first letter; Enter commits.
                // (Not mar7aba: the Esc above taught "raw Latin first" for it — sticky choice.)
                ("shukran\ta\n", "شَكراً"), // U+0634 U+064E U+0643 U+0631 U+0627 U+064B
                // Owner requests 2026-09-23: Shift+Space commits the Latin word; mouse selection.
                ("hello\u{E003}", "hello "),
                // 2nd candidate three ways: ↓ + Space, click on row 2, wheel down + Space.
                ("mar7aba\u{E006} ", &row2),
                ("mar7aba\u{E001}", &row2),
                ("mar7aba\u{E002} ", &row2),
                ("shukran\t\u{E004}\n", "شكرا"), // clear all diacritics (drops the tanween)
                ("shukran\t\u{E005}\n", "شُكراً"), // U+0634 U+064F ...: damma on the 1st letter
                // Owner request 2026-09-25: the header's Settings tab starts the Settings app; its
                // window takes the focus, which finalizes the word as shown (U+0645 ... U+064B).
                ("mar7aba\u{E007}", "مرحباً"),
                // The app clears its text while the diacritics editor (or the list) is open: that word
                // is gone with it, and typing goes on normally with a fresh word.
                ("shukran\t\u{E008}mar7aba ", "مرحباً "), // U+0645 U+0631 U+062D U+0628 U+0627 U+064B
                ("mar7\u{E008}shukran ", "شكراً "),       // U+0634 U+0643 U+0631 U+0627 U+064B
                // A letter that is not an editor command inserts the edited word and starts a new
                // one (it used to be swallowed; Esc then keeps the new word in Latin).
                ("shukran\tb", "شكراًb"),
                // Focus leaves and comes back mid-word: the word stays as shown, typing goes on.
                ("shukran\t\u{E009}mar7aba ", "شكراًمرحباً "),
                // Every word start also reads the field's input scopes (docs/02 §7, R9). RichEdit does
                // not report them (GetValue fails), which must mean "no scope": normal typing above.
            ];
            // Quiet mode: create the popup with a warm-up word, then make it transparent.
            let _ = type_keys(&sink, &ctx, "mar7");
            // docs/02 §9: the popup is owned by the field's top-level window, which keeps it in that
            // window's z-order band (Windows Search / Start draw above unowned windows).
            {
                use windows::Win32::UI::WindowsAndMessaging::{
                    GetAncestor, GetWindow, GA_ROOT, GW_OWNER,
                };
                let root = GetAncestor(edit, GA_ROOT);
                let owner = popup().and_then(|h| GetWindow(h, GW_OWNER).ok());
                if owner != Some(root) {
                    println!("FAIL: popup owner {owner:?}, expected the host window {root:?}");
                    return 5;
                }
                println!("PASS popup is owned by the host window");

                // docs/02 §9: the popup follows the composition when the host reports that the field
                // moved (ITfTextLayoutSink).
                use windows::Win32::UI::WindowsAndMessaging::{
                    GetWindowRect, SetWindowPos, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
                };
                let rect = |h: HWND| {
                    let mut r = windows::Win32::Foundation::RECT::default();
                    let _ = GetWindowRect(h, &mut r);
                    r
                };
                if let Some(p) = popup() {
                    let (host0, pop0) = (rect(root), rect(p));
                    let _ = SetWindowPos(
                        root,
                        None,
                        host0.left,
                        host0.top + 60,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                    pump();
                    // Hosts like Start report a moved field through ITfTextLayoutSink (RichEdit only does
                    // for text changes), so report this move the way such a host does.
                    if let (Ok(sink), Ok(view)) = (
                        tip.cast::<windows::Win32::UI::TextServices::ITfTextLayoutSink>(),
                        ctx.GetActiveView(),
                    ) {
                        let _ = sink.OnLayoutChange(
                            &ctx,
                            windows::Win32::UI::TextServices::TF_LC_CHANGE,
                            &view,
                        );
                    }
                    pump();
                    let pop1 = rect(p);
                    let (dx, dy) = (pop1.left - pop0.left, pop1.top - pop0.top);
                    let _ = SetWindowPos(
                        root,
                        None,
                        host0.left,
                        host0.top,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                    pump();
                    // Vertical only: the list is right-aligned to the word and clamped at the screen's left
                    // edge, so a horizontal move near that edge need not move it.
                    if (dx, dy) != (0, 60) {
                        println!(
                            "FAIL: popup moved by ({dx}, {dy}) when the host moved by (0, 60)"
                        );
                        return 6;
                    }
                    println!("PASS popup follows the field when its window moves");
                }
            }
            hide_popup();
            let (esc_w, esc_l) = key(0x1B);
            let _ = sink.OnKeyDown(&ctx, esc_w, esc_l);
            pump();
            let mut failures = 0;
            // Every scenario runs several times in one process: edit-session ordering bugs are
            // intermittent (T3A_ROUNDS overrides; default 3).
            let rounds: usize = std::env::var("T3A_ROUNDS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(3);
            let all: Vec<&(&str, &str)> = (0..rounds).flat_map(|_| scenarios.iter()).collect();
            for (keys, expected) in all {
                let _ = SetWindowTextW(edit, w!(""));
                pump();
                let ok = type_keys(&sink, &ctx, keys);
                // Close any still-open composition so the control text is final.
                let (esc_w, esc_l) = key(0x1B);
                let _ = sink.OnKeyDown(&ctx, esc_w, esc_l);
                pump();
                let got = text(edit);
                let pass = ok && got == *expected;
                println!(
                    "{} {:<22} -> {:?} (expected {:?})",
                    if pass { "PASS" } else { "FAIL" },
                    format!("{keys:?}"),
                    got,
                    expected
                );
                if !pass {
                    failures += 1;
                }
            }

            if let Err(e) = check_shared_mode(&tm) {
                println!("FAIL: shared mode: {e}");
                failures += 1;
            } else {
                println!("PASS shared mode: a click here switches the other app too");
            }
            if let Err(e) = check_tray_settings_and_hide(&tm, &sink, &ctx) {
                println!("FAIL: tray Settings/Hide: {e}");
                failures += 1;
            } else {
                println!("PASS tray: Typing shortcuts… opens Settings there; Hide; back on");
            }

            if let Err(e) = check_click_hands_off(&tm) {
                println!("FAIL: click on ع: {e}");
                failures += 1;
            } else {
                println!("PASS click on ع: Windows' Latin keyboard (English first); on A: Arabic");
            }

            let _ = tip.Deactivate();
            pump();
            TM.with(|t| t.borrow_mut().take());
            let _ = tm.Deactivate();
            println!("{} scenario(s) failed", failures);
            if failures == 0 {
                0
            } else {
                1
            }
        }
    }
}
