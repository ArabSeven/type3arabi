//! Hotkey spec parsing shared by the companion and the Settings app (docs/13 `general.global_hotkey`),
//! and the companion's keyboard-list rules (`stray_arabic_layout`, `arabic_hotkey_target`).
//! `profile` (Windows): enabling the keyboard for the signed-in user, used by the companion and by
//! the Settings app.

#[cfg(windows)]
pub mod profile;

/// The companion's always-visible switch icon in the notification area (docs/05 §6.2): its text, in
/// the Windows display language only (Arabic → Arabic, otherwise English), and how it finds the app
/// the user was typing in (no hooks, R5).
pub mod switcher {
    pub const CMD_SWITCH: u32 = 1;
    pub const CMD_SHORTCUTS: u32 = 2;
    pub const CMD_SETTINGS: u32 = 3;
    pub const CMD_HIDE: u32 = 4;
    /// Open Windows' taskbar settings, where only the user can move the icon out of the overflow.
    pub const CMD_KEEP_VISIBLE: u32 = 5;
    /// A separator in `menu`.
    pub const SEPARATOR: u32 = 0;

    /// The icon's tooltip (`NOTIFYICONDATAW::szTip`: at most 127 UTF-16 units). It names the global
    /// hotkey when it is on, so the click teaches the shortcut for next time.
    pub fn tooltip(arabic_ui: bool, hotkey: Option<&str>) -> String {
        let base = if arabic_ui {
            "اكتب عربي: انقر للكتابة بالعربية، وانقر مرة أخرى للرجوع"
        } else {
            "Type3arabi: click to type Arabic, click again to switch back"
        };
        let mut t = match hotkey {
            // U+200E keeps a Latin chord in its own order after Arabic text.
            Some(k) if arabic_ui => format!("{base} (\u{200E}{k})"),
            Some(k) => format!("{base} ({k})"),
            None => base.to_string(),
        };
        while t.encode_utf16().count() > 127 {
            t.pop();
        }
        t
    }

    /// The right-click menu: (command, label); `SEPARATOR` = a separator line.
    pub fn menu(arabic_ui: bool, hotkey: Option<&str>) -> Vec<(u32, String)> {
        let t = |en: &str, ar: &str| if arabic_ui { ar } else { en }.to_string();
        let mut switch = t(
            "Switch to or from Type3arabi",
            "التبديل إلى «اكتب عربي» أو منه",
        );
        if let Some(k) = hotkey {
            switch = format!("{switch}\t{k}");
        }
        vec![
            (CMD_SWITCH, switch),
            (SEPARATOR, String::new()),
            (CMD_SHORTCUTS, t("Typing shortcuts…", "اختصارات الكتابة…")),
            (CMD_SETTINGS, t("Settings…", "الإعدادات…")),
            (SEPARATOR, String::new()),
            (
                CMD_KEEP_VISIBLE,
                t(
                    "Keep icon always visible in taskbar…",
                    "إبقاء الأيقونة ظاهرة دائماً في شريط المهام…",
                ),
            ),
            (CMD_HIDE, t("Hide this icon", "إخفاء هذه الأيقونة")),
        ]
    }

    /// What to do on Windows' Taskbar page, shown as a notification from the icon just before the page
    /// opens (Windows has no link to the section itself). `(title, text)`, within `szInfoTitle` (63)
    /// and `szInfo` (255) UTF-16 units. "Type3arabi" is the name Windows lists (the exe's
    /// FileDescription), so it stays Latin in the Arabic text, isolated by U+2068/U+2069.
    pub fn keep_visible_tip(arabic_ui: bool) -> (String, String) {
        if arabic_ui {
            (
                "إبقاء أيقونة «اكتب عربي» ظاهرة".into(),
                "في الصفحة التي تُفتح الآن: افتح «أيقونات علبة النظام الأخرى» \
                 (\u{2068}Other system tray icons\u{2069}) وشغّل \u{2068}Type3arabi\u{2069}."
                    .into(),
            )
        } else {
            (
                "Keep the Type3arabi icon visible".into(),
                "On the page that opens now: expand \"Other system tray icons\" and switch \
                 \"Type3arabi\" on."
                    .into(),
            )
        }
    }

    /// Window classes that are never "the app the user was typing in": the taskbars, the desktop
    /// and the notification-area overflow. The click on the icon makes the taskbar the foreground
    /// window, so the companion looks past these, top of the z-order down.
    pub fn is_shell_class(class: &str) -> bool {
        const SHELL: [&str; 7] = [
            "Shell_TrayWnd",
            "Shell_SecondaryTrayWnd",
            "NotifyIconOverflowWindow",
            "TopLevelWindowForOverflowXamlIsland",
            "Progman",
            "WorkerW",
            "Windows.UI.Core.CoreWindow",
        ];
        SHELL.contains(&class)
    }
}

/// Should the companion drop this ar-SA keyboard layout ("0401:<KLID>")? Only an *Arabic* layout
/// (KLID ending in 0401, e.g. Arabic 101 = "0401:00000401") that the user did not keep. Windows'
/// hidden US layout under Arabic ("0401:00000409"), which the TIP runs on, is never a stray.
pub fn stray_arabic_layout(layout: &str, keep: &[String]) -> bool {
    layout.len() == 13
        && layout[..5].eq_ignore_ascii_case("0401:")
        && layout.ends_with("0401")
        && !keep.iter().any(|k| k.eq_ignore_ascii_case(layout))
}

/// The Arabic keyboard the hotkey switches to, from the session's loaded HKLs (raw values). Type3arabi
/// runs on Windows' hidden non-Arabic base layout under Arabic (e.g. 0x04090401), so that one wins
/// over a real Arabic layout (0x04010401 = Arabic 101) whatever the load order.
pub fn arabic_hotkey_target(loaded: &[usize]) -> Option<usize> {
    const ARABIC: usize = 0x01;
    let arabic = || loaded.iter().copied().filter(|h| h & 0x3FF == ARABIC);
    arabic()
        .find(|h| (h >> 16) & 0x3FF != ARABIC)
        .or_else(|| arabic().next())
}

/// The Latin keyboard the hotkey (and the switch icon) goes back to when the app has no remembered
/// one: English first, else the first non-Arabic layout (same rule as the TIP's tray click,
/// t3a-tip traymenu::latin_layout; Owner 2026-12-04).
pub fn latin_hotkey_target(loaded: &[usize]) -> Option<usize> {
    const ARABIC: usize = 0x01;
    const ENGLISH: usize = 0x09;
    let latin = || loaded.iter().copied().filter(|h| h & 0x3FF != ARABIC);
    latin()
        .find(|h| h & 0x3FF == ENGLISH)
        .or_else(|| latin().next())
}

/// Gaps between the companion's sign-in checks for stray keyboards (after the one at start): at
/// 20 s, 1 min and 3 min, while Windows is still loading the session's keyboards. Always run.
const SIGN_IN_GAPS_MS: [u32; 3] = [20_000, 40_000, 120_000];
/// The periodic check afterwards (`privacy.remove_stray_keyboards`, Owner 2026-09-26: not time
/// critical, so every 5 minutes).
pub const STRAY_CHECK_EVERY_MS: u32 = 5 * 60_000;

/// Delay before the next stray-keyboard check, when `done` checks have run (the first at start).
/// `None` = no more checks: the sign-in checks are over and the periodic one is off.
pub fn next_stray_check_ms(done: usize, periodic: bool) -> Option<u32> {
    match SIGN_IN_GAPS_MS.get(done.saturating_sub(1)) {
        Some(ms) if done > 0 => Some(*ms),
        _ if periodic => Some(STRAY_CHECK_EVERY_MS),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HotkeySpec {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    /// Windows virtual-key code of the main key.
    pub vk: u16,
}

/// Parse `"Ctrl+Alt+A"`, `"Win+Shift+Space"`, `"Ctrl+Alt+F9"`… Modifiers are case-insensitive; at least one
/// modifier is required (bare keys would hijack typing).
pub fn parse(s: &str) -> Result<HotkeySpec, String> {
    let mut h = HotkeySpec {
        ctrl: false,
        alt: false,
        shift: false,
        win: false,
        vk: 0,
    };
    let parts: Vec<&str> = s.split('+').map(str::trim).collect();
    let (key, mods) = parts.split_last().ok_or("empty hotkey")?;
    for m in mods {
        match m.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => h.ctrl = true,
            "alt" => h.alt = true,
            "shift" => h.shift = true,
            "win" | "windows" => h.win = true,
            other => return Err(format!("unknown modifier '{other}'")),
        }
    }
    if !(h.ctrl || h.alt || h.win) {
        return Err("hotkey needs Ctrl, Alt or Win".into());
    }
    h.vk = vk_of(key).ok_or_else(|| format!("unknown key '{key}'"))?;
    Ok(h)
}

fn vk_of(key: &str) -> Option<u16> {
    let k = key.to_ascii_uppercase();
    let b = k.as_bytes();
    if b.len() == 1 && (b[0].is_ascii_uppercase() || b[0].is_ascii_digit()) {
        return Some(b[0] as u16); // VK_A..VK_Z, VK_0..VK_9 equal their ASCII codes
    }
    if let Some(n) = k.strip_prefix('F').and_then(|n| n.parse::<u16>().ok()) {
        if (1..=24).contains(&n) {
            return Some(0x70 + n - 1);
        }
    }
    Some(match k.as_str() {
        "SPACE" => 0x20,
        "TAB" => 0x09,
        "ENTER" => 0x0D,
        "`" | "BACKQUOTE" => 0xC0,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Regression (Owner 2026-09-25): Arabic 101 back in Win+Space after a reinstall and restart.
    #[test]
    fn only_unchosen_arabic_layouts_are_strays() {
        let tip =
            "0401:{8A4B9277-1E2E-45E0-92A2-83FED833D8BF}{90D49398-54D3-4F08-9C15-0B38D0820A87}";
        let only_tip = vec![tip.to_string()];
        assert!(stray_arabic_layout("0401:00000401", &only_tip));
        assert!(!stray_arabic_layout("0401:00000409", &only_tip)); // hidden base layout
        let with_101 = vec![tip.to_string(), "0401:00000401".to_string()];
        assert!(!stray_arabic_layout("0401:00000401", &with_101)); // the user's own choice
        assert!(!stray_arabic_layout(tip, &[])); // never a TIP
        assert!(!stray_arabic_layout("0409:00000401", &[])); // other languages untouched
    }
    // Regression (Owner 2026-09-26): with a stray Arabic 101 loaded first, the hotkey picked it.
    #[test]
    fn hotkey_prefers_the_type3arabi_base_layout() {
        let (us, ar101, ar_on_us) = (0x0409_0409, 0x0401_0401, 0x0409_0401);
        assert_eq!(arabic_hotkey_target(&[us, ar101, ar_on_us]), Some(ar_on_us));
        assert_eq!(arabic_hotkey_target(&[us, ar101]), Some(ar101)); // only Arabic 101: still Arabic
        assert_eq!(arabic_hotkey_target(&[us]), None);
    }
    #[test]
    fn stray_checks_at_sign_in_then_every_five_minutes_if_enabled() {
        let gaps = |periodic| {
            (1..6)
                .map(|n| next_stray_check_ms(n, periodic))
                .collect::<Vec<_>>()
        };
        let five = Some(300_000);
        assert_eq!(
            gaps(true),
            [Some(20_000), Some(40_000), Some(120_000), five, five]
        );
        // Turned off in Settings: the sign-in checks still run, then none.
        assert_eq!(
            gaps(false),
            [Some(20_000), Some(40_000), Some(120_000), None, None]
        );
    }
    #[test]
    fn back_to_english_first() {
        let (us, fr, ar101, t3a_base) = (0x0409_0409, 0x040C_040C, 0x0401_0401, 0x0409_0401);
        assert_eq!(latin_hotkey_target(&[fr, t3a_base, ar101, us]), Some(us));
        assert_eq!(latin_hotkey_target(&[ar101, fr]), Some(fr));
        assert_eq!(latin_hotkey_target(&[ar101, t3a_base]), None);
    }
    #[test]
    fn switch_icon_text_follows_the_display_language() {
        use switcher::*;
        assert_eq!(
            tooltip(false, Some("Ctrl+Alt+A")),
            "Type3arabi: click to type Arabic, click again to switch back (Ctrl+Alt+A)"
        );
        // "اكتب عربي" U+0627 U+0643 U+062A U+0628 U+0020 U+0639 U+0631 U+0628 U+064A; U+200E before the chord.
        let ar = tooltip(true, Some("Ctrl+Alt+A"));
        assert!(ar.starts_with("اكتب عربي") && ar.ends_with("(\u{200E}Ctrl+Alt+A)"));
        assert!(!tooltip(true, None).contains('('));
        assert!(
            tooltip(true, Some("Ctrl+Alt+Shift+F12"))
                .encode_utf16()
                .count()
                <= 127
        );
        let m = menu(false, Some("Ctrl+Alt+A"));
        assert_eq!(
            m[0],
            (
                CMD_SWITCH,
                "Switch to or from Type3arabi\tCtrl+Alt+A".into()
            )
        );
        assert_eq!(m.last().unwrap().0, CMD_HIDE);
        assert!(m.iter().any(|(c, _)| *c == CMD_KEEP_VISIBLE));
        for arabic in [false, true] {
            let (title, text) = keep_visible_tip(arabic);
            assert!(title.encode_utf16().count() <= 63 && text.encode_utf16().count() <= 255);
            assert!(text.contains("Type3arabi") && text.contains("Other system tray icons"));
        }
        // One label language per menu: no English words in the Arabic one.
        assert!(menu(true, None)
            .iter()
            .all(|(_, t)| !t.chars().any(|c| c.is_ascii_alphabetic())));
    }
    #[test]
    fn the_shell_is_never_the_target_app() {
        assert!(switcher::is_shell_class("Shell_TrayWnd"));
        assert!(switcher::is_shell_class("Progman"));
        assert!(!switcher::is_shell_class("Notepad"));
        assert!(!switcher::is_shell_class("Chrome_WidgetWin_1"));
    }
    #[test]
    fn parses_defaults_and_rejects_bare_keys() {
        let h = parse("Ctrl+Alt+A").unwrap();
        assert!(h.ctrl && h.alt && !h.shift && !h.win && h.vk == 0x41);
        assert_eq!(parse("win+shift+space").unwrap().vk, 0x20);
        assert_eq!(parse("Ctrl+F9").unwrap().vk, 0x78);
        assert!(parse("Shift+A").is_err());
        assert!(parse("A").is_err());
        assert!(parse("Ctrl+Hyper+A").is_err());
    }
}
