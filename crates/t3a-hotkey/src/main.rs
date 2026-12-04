//! t3a-hotkey — global activation hotkey companion (docs/02 §11) and small installer helper.
//!
//!   t3a-hotkey.exe                    at sign-in: runs the hotkey, the switch icon (switch_icon.rs)
//!                                     and keeps the keyboard list tidy; exits after the sign-in
//!                                     checks if all three are off in Settings
//!   t3a-hotkey.exe --tidy             unload Arabic layouts the user did not choose (see profile.rs)
//!   t3a-hotkey.exe --enable-profile   enable the Type3arabi keyboard for the signed-in user
//!   t3a-hotkey.exe --disable-profile  remove it from the user's keyboards
//!   t3a-hotkey.exe --restart-warning  explain what may not work until the next restart
//!   t3a-hotkey.exe --list-profiles    print the user's input profiles (what Win+Space lists)
//!
//! Hotkey loop: a hidden window registers the hotkey (MOD_NOREPEAT); WM_HOTKEY switches the
//! foreground window between the Arabic (Type3arabi) keyboard and the last non-Arabic one (English
//! first) via WM_INPUTLANGCHANGEREQUEST. A click on the switch icon does the same for the app the user
//! was in (switch_icon.rs). No hooks (R5). The Settings app posts `WM_APP_RELOAD` to the window class
//! `Type3arabi_Hotkey` after changing settings (a hidden top-level window since 1.1.5, so it can own
//! the notification icon; message-only before). Tidy-up: checks at start, 20 s, 1 min and 3 min, then
//! every 5 minutes if `privacy.remove_stray_keyboards` is on. Each check compares the session's loaded
//! layouts (one user32 call) and runs `profile::tidy` only when they changed, so an Arabic 101 that
//! Windows loads later (sign-in screen, unlock, an app) does not stay in the list.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod switch_icon;

fn main() {
    #[cfg(not(windows))]
    eprintln!("t3a-hotkey runs on Windows only.");
    #[cfg(windows)]
    std::process::exit(win::main());
}

#[cfg(windows)]
mod win {
    use crate::switch_icon;
    use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicUsize, Ordering};
    use t3a_engine::Config;
    use t3a_hotkey::{parse, switcher, HotkeySpec};
    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::{
        GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, WPARAM,
    };
    use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyboardLayout, GetKeyboardLayoutList, RegisterHotKey, UnregisterHotKey, HKL,
        HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetForegroundWindow, GetMessageW,
        GetWindowThreadProcessId, KillTimer, MessageBoxW, PostMessageW, PostQuitMessage,
        RegisterClassW, SetTimer, MB_ICONINFORMATION, MB_OK, MSG, WM_APP, WM_HOTKEY,
        WM_INPUTLANGCHANGEREQUEST, WM_TIMER, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
    };

    /// Sent by the Settings app after it rewrote `config.toml`.
    pub const WM_APP_RELOAD: u32 = WM_APP + 1;
    const HOTKEY_ID: i32 = 1;
    const TIDY_TIMER: usize = 1;
    const LANG_ARABIC: u16 = 0x01;

    pub fn main() -> i32 {
        let arg = std::env::args().nth(1).unwrap_or_default();
        match arg.as_str() {
            "--enable-profile" => t3a_hotkey::profile::enable(),
            "--disable-profile" => t3a_hotkey::profile::disable(),
            "--list-profiles" => {
                list_profiles();
                0
            }
            "--restart-warning" => {
                restart_warning();
                0
            }
            "--last-app" => {
                // Diagnostics: which window a click on the switch icon would go back to (class and
                // process id only, never titles or text).
                let w = switch_icon::last_app_window().map(switch_icon::describe);
                print_out(&format!(
                    "{w:?}
"
                ));
                0
            }
            "--tidy" => {
                let _ = t3a_hotkey::profile::tidy();
                0
            }
            _ => run_companion(),
        }
    }

    /// Loaded layouts at the last tidy-up that left nothing behind (message thread only). Only the
    /// list is compared, so a user's own Arabic 101 costs one tidy-up per change, not one per tick.
    static TIDY_SEEN: std::sync::Mutex<Vec<usize>> = std::sync::Mutex::new(Vec::new());

    /// Tidy up if the session's loaded layouts changed since the last clean check. Windows loads
    /// layouts during sign-in, on unlock and when apps ask, so this runs at start and on the timer.
    fn tidy_if_changed() {
        let now = t3a_hotkey::profile::loaded_layouts();
        let mut seen = TIDY_SEEN.lock().unwrap_or_else(|e| e.into_inner());
        if *seen == now {
            return;
        }
        let done = t3a_hotkey::profile::tidy();
        // Remember the list only when nothing was left behind, so a failed unload is retried.
        *seen = if done.failed == 0 {
            t3a_hotkey::profile::loaded_layouts()
        } else {
            Vec::new()
        };
    }

    fn load_config() -> Config {
        std::fs::read_to_string(t3a_paths::config_path())
            .map(|t| Config::parse(&t).0)
            .unwrap_or_default()
    }

    /// Print every input profile (to the calling console; this is a GUI-subsystem exe).
    fn list_profiles() {
        let mut out = String::from(
            "lang  kind    enabled  name
",
        );
        for p in t3a_hotkey::profile::list_profiles(0) {
            out.push_str(&format!(
                "{:04X}  {:<6}  {:<7}  {}
",
                p.lang,
                if p.tip { "tip" } else { "layout" },
                p.enabled,
                p.name
            ));
        }
        print_out(&out);
    }

    /// Print to the calling console; this is a GUI-subsystem exe.
    fn print_out(out: &str) {
        use std::io::Write;
        // Redirected output (pipe/file) works as is; a bare GUI-subsystem exe has to attach to the
        // console it was started from.
        if std::io::stdout().write_all(out.as_bytes()).is_err() {
            // SAFETY: attaching to the parent console has no preconditions; failure = no console.
            if unsafe { AttachConsole(ATTACH_PARENT_PROCESS) }.is_ok() {
                let _ = std::fs::OpenOptions::new()
                    .write(true)
                    .open("CONOUT$")
                    .and_then(|mut f| f.write_all(out.as_bytes()));
            }
        }
    }

    fn restart_warning() {
        // The message box lays text out left to right: a trailing RLM (U+200F) after each Arabic line keeps
        // its final period at the end of the Arabic sentence instead of its start (Owner, 2026-09-25).
        let text = "Type3arabi is installed and works in apps you open from now on.\n\n\
            Until you restart (or sign out and back in), apps that were already open may not \
            list Type3arabi, may keep an older version, or may need to be reopened. If typing \
            behaves oddly, restart first.\n\n\
            تم تثبيت «اكتب عربي» ويعمل في البرامج التي تفتحها من الآن.\u{200F}\n\
            إلى أن تعيد تشغيل الجهاز (أو تسجّل الخروج ثم الدخول)، قد لا تظهر لوحة «اكتب عربي» في البرامج \
            المفتوحة مسبقاً أو قد تستخدم نسخة أقدم. إذا لاحظت سلوكاً غريباً فأعد التشغيل أولاً.\u{200F}";
        let t: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: plain modal message box with NUL-terminated strings.
        unsafe {
            MessageBoxW(
                None,
                PCWSTR(t.as_ptr()),
                w!("Type3arabi — restart recommended"),
                MB_OK | MB_ICONINFORMATION,
            );
        }
    }

    fn modifiers(h: &HotkeySpec) -> HOT_KEY_MODIFIERS {
        let mut m = MOD_NOREPEAT;
        if h.ctrl {
            m |= MOD_CONTROL;
        }
        if h.alt {
            m |= MOD_ALT;
        }
        if h.shift {
            m |= MOD_SHIFT;
        }
        if h.win {
            m |= MOD_WIN;
        }
        m
    }

    /// (Re)register the configured hotkey on `hwnd`. Returns false if disabled or taken.
    fn register(hwnd: HWND) -> bool {
        // SAFETY: plain Win32 calls on our own window.
        unsafe {
            let _ = UnregisterHotKey(Some(hwnd), HOTKEY_ID);
            let config = load_config();
            HOTKEY_ON.store(false, Ordering::Relaxed);
            if !config.global_hotkey_enabled {
                t3a_paths::write_hotkey_status("off", "");
                return false;
            }
            if t3a_engine::config::reserved_shortcut(&config.global_hotkey).is_some() {
                // A system-wide copy of e.g. Ctrl+C would break copying in every app.
                t3a_paths::log_error(
                    "global_hotkey: reserved by Windows or common apps; not registered",
                );
                t3a_paths::write_hotkey_status("reserved", &config.global_hotkey);
                return false;
            }
            let Ok(spec) = parse(&config.global_hotkey) else {
                t3a_paths::log_error("global_hotkey: invalid value in config.toml");
                t3a_paths::write_hotkey_status("invalid", &config.global_hotkey);
                return false;
            };
            if RegisterHotKey(Some(hwnd), HOTKEY_ID, modifiers(&spec), spec.vk as u32).is_err() {
                t3a_paths::log_error("global_hotkey: already used by another program");
                t3a_paths::write_hotkey_status("taken", &config.global_hotkey);
                return false;
            }
            t3a_paths::write_hotkey_status("ok", &config.global_hotkey);
            HOTKEY_ON.store(true, Ordering::Relaxed);
            true
        }
    }

    fn primary_lang(hkl: HKL) -> u16 {
        (hkl.0 as usize as u16) & 0x3FF
    }

    /// Last non-Arabic keyboard of the foreground window (message thread only).
    static LAST_LATIN: AtomicIsize = AtomicIsize::new(0);

    /// Is the global hotkey registered (message thread only)? The switch icon names it if so.
    static HOTKEY_ON: AtomicBool = AtomicBool::new(false);

    fn hotkey_text(config: &Config) -> Option<String> {
        HOTKEY_ON
            .load(Ordering::Relaxed)
            .then(|| config.global_hotkey.clone())
    }

    /// Switch `fg` between Arabic (Type3arabi) and the last non-Arabic keyboard.
    fn toggle(fg: HWND) {
        // SAFETY: plain Win32 queries on a top-level window.
        unsafe {
            if fg.is_invalid() {
                return;
            }
            let tid = GetWindowThreadProcessId(fg, None);
            let cur = GetKeyboardLayout(tid);
            let mut list = [HKL::default(); 32];
            let n = (GetKeyboardLayoutList(Some(&mut list)) as usize).min(32);
            let loaded = &list[..n];
            let target = if primary_lang(cur) == LANG_ARABIC {
                let last = HKL(LAST_LATIN.load(Ordering::Relaxed) as *mut _);
                if loaded.contains(&last) {
                    Some(last)
                } else {
                    t3a_hotkey::latin_hotkey_target(
                        &loaded.iter().map(|h| h.0 as usize).collect::<Vec<_>>(),
                    )
                    .map(|h| HKL(h as *mut _))
                }
            } else {
                LAST_LATIN.store(cur.0 as isize, Ordering::Relaxed);
                t3a_hotkey::arabic_hotkey_target(
                    &loaded.iter().map(|h| h.0 as usize).collect::<Vec<_>>(),
                )
                .map(|h| HKL(h as *mut _))
            };
            if let Some(hkl) = target {
                let _ = PostMessageW(
                    Some(fg),
                    WM_INPUTLANGCHANGEREQUEST,
                    WPARAM(0),
                    LPARAM(hkl.0 as isize),
                );
            }
        }
    }

    unsafe extern "system" fn wndproc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        match msg {
            WM_HOTKEY if w.0 as i32 == HOTKEY_ID => {
                toggle(GetForegroundWindow());
                LRESULT(0)
            }
            WM_APP_RELOAD => {
                register(h);
                sync_icon(h, false);
                schedule_tidy(h);
                LRESULT(0)
            }
            switch_icon::WM_APP_ICON => {
                match switch_icon::event(w, l) {
                    switch_icon::Event::Switch => switch_icon::begin_switch(h),
                    switch_icon::Event::Menu(x, y) => {
                        let hotkey = hotkey_text(&load_config());
                        match switch_icon::menu(h, x, y, hotkey.as_deref()) {
                            Some(switcher::CMD_SWITCH) => switch_icon::begin_switch(h),
                            Some(switcher::CMD_SHORTCUTS) => {
                                switch_icon::open_settings(Some("shortcuts"))
                            }
                            Some(switcher::CMD_SETTINGS) => switch_icon::open_settings(None),
                            Some(switcher::CMD_KEEP_VISIBLE) => {
                                switch_icon::open_settings(Some("icon"))
                            }
                            Some(switcher::CMD_HIDE) => {
                                hide_icon();
                                sync_icon(h, false);
                                schedule_tidy(h);
                            }
                            _ => {}
                        }
                    }
                    switch_icon::Event::Hover => switch_icon::hovered(),
                    switch_icon::Event::None => {}
                }
                LRESULT(0)
            }
            m if m == switch_icon::taskbar_created() => {
                sync_icon(h, true);
                LRESULT(0)
            }
            WM_TIMER if w.0 == switch_icon::SWITCH_TIMER => {
                switch_icon::finish_switch(h, toggle);
                LRESULT(0)
            }
            WM_TIMER if w.0 == TIDY_TIMER => {
                tidy_if_changed();
                TIDY_CHECKS.fetch_add(1, Ordering::Relaxed);
                schedule_tidy(h);
                LRESULT(0)
            }
            _ => DefWindowProcW(h, msg, w, l),
        }
    }

    /// Show, update or remove the switch icon to match the settings.
    fn sync_icon(hwnd: HWND, force: bool) {
        let config = load_config();
        switch_icon::sync(
            hwnd,
            config.switch_icon,
            hotkey_text(&config).as_deref(),
            force,
        );
    }

    /// "Hide this icon": `appearance.switch_icon = false` in config.toml (Settings can turn it back
    /// on). Written to a temporary file and renamed, as the TIP does, so no reader sees half a file.
    fn hide_icon() {
        let path = t3a_paths::config_path();
        let mut config = load_config();
        config.switch_icon = false;
        let tmp = path.with_extension("toml.hotkey-tmp");
        let ok = path
            .parent()
            .is_some_and(|d| std::fs::create_dir_all(d).is_ok())
            && std::fs::write(&tmp, config.to_toml()).is_ok()
            && std::fs::rename(&tmp, &path).is_ok();
        if !ok {
            let _ = std::fs::remove_file(&tmp);
            t3a_paths::log_error("switch icon: could not save the settings");
        }
    }

    /// Stray-keyboard checks run so far (message thread only).
    static TIDY_CHECKS: AtomicUsize = AtomicUsize::new(0);

    /// Arm the timer for the next check, or stop checking; with the hotkey off too, quit.
    fn schedule_tidy(hwnd: HWND) {
        let config = load_config();
        let done = TIDY_CHECKS.load(Ordering::Relaxed);
        // SAFETY: timer calls on our own window; PostQuitMessage ends this thread's loop.
        unsafe {
            match t3a_hotkey::next_stray_check_ms(done, config.remove_stray_keyboards) {
                Some(ms) => {
                    SetTimer(Some(hwnd), TIDY_TIMER, ms, None);
                }
                None => {
                    let _ = KillTimer(Some(hwnd), TIDY_TIMER);
                    if !config.global_hotkey_enabled && !config.switch_icon {
                        PostQuitMessage(0);
                    }
                }
            }
        }
    }

    /// The companion: hotkey (if enabled) and the keyboard-list tidy-up. Idle cost: blocked in
    /// `GetMessageW` between timer ticks that make one user32 call.
    fn run_companion() -> i32 {
        // SAFETY: single-instance mutex, message-only window and a standard message loop.
        unsafe {
            let _mutex = CreateMutexW(None, true, w!("Local\\Type3arabi.Hotkey"));
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = t3a_hotkey::profile::tidy();
                return 0;
            }
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let class = w!("Type3arabi_Hotkey");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: hinst.into(),
                lpszClassName: class,
                ..Default::default()
            };
            RegisterClassW(&wc);
            // A hidden top-level window (never shown): a message-only one cannot own a notification
            // icon's menu nor receive the TaskbarCreated broadcast.
            let Ok(hwnd) = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                class,
                class,
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(hinst.into()),
                None,
            ) else {
                return 1;
            };
            switch_icon::taskbar_created();
            register(hwnd);
            sync_icon(hwnd, false);
            tidy_if_changed();
            TIDY_CHECKS.store(1, Ordering::Relaxed);
            schedule_tidy(hwnd);
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                DispatchMessageW(&msg);
            }
        }
        0
    }
}
