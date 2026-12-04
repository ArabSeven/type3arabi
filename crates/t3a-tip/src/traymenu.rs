//! The tray (input-indicator) menu as data (docs/05 §6, docs/02 §10): which items it shows, in which
//! language, what is checked and greyed, and what each command does to the config. Portable and tested
//! everywhere; `win/langbar.rs` turns the items into a native popup menu.
//!
//! One language per menu, never mixed: Arabic when Windows' display language is Arabic, else English.

use t3a_engine::Config;

/// Mode radios: Arabic, and Latin letters inside Type3arabi (the Ctrl+Space mode).
pub const CMD_ARABIC: u32 = 1;
pub const CMD_LATIN: u32 = 2;
/// Hand the app over to Windows' own Latin keyboard (English first): what a left click on ع does.
pub const CMD_WINDOWS_LATIN: u32 = 3;
/// Dialect radios: `CMD_DIALECT + i` for `DIALECTS[i]`.
pub const CMD_DIALECT: u32 = 10;
pub const CMD_COMPLETIONS: u32 = 20;
pub const CMD_JOIN_AL: u32 = 21;
pub const CMD_PUNCTUATION: u32 = 22;
pub const CMD_EASTERN_NUMERALS: u32 = 23;
pub const CMD_REEDIT: u32 = 24;
/// Allah-form radios: `CMD_ALLAH + i` for `ALLAH_FORMS[i]`.
pub const CMD_ALLAH: u32 = 30;
pub const CMD_TANWEEN: u32 = 35;
pub const CMD_RELAXED_HAMZA: u32 = 36;
pub const CMD_LEARNING: u32 = 40;
pub const CMD_STICKY: u32 = 41;
pub const CMD_SHORTCUTS_PAGE: u32 = 50;
pub const CMD_SETTINGS: u32 = 51;
pub const CMD_HIDE: u32 = 60;

/// `[dialect] profile` values with their menu labels (English, Arabic).
pub const DIALECTS: [(&str, &str, &str); 7] = [
    ("auto", "Automatic", "تلقائي"),
    ("LEV", "Levantine", "شامي"),
    ("EGY", "Egyptian", "مصري"),
    ("GLF", "Gulf", "خليجي"),
    ("IRQ", "Iraqi", "عراقي"),
    ("MAG", "Maghrebi", "مغربي"),
    ("MSA", "Standard Arabic", "فصحى"),
];

/// `[style] allah_form` values; the label is the word itself, in both languages.
pub const ALLAH_FORMS: [(&str, &str); 4] = [
    ("shadda", "اللّه"),        // U+0627 U+0644 U+0644 U+0651 U+0647
    ("shadda_fatha", "اللَّه"),  // U+0627 U+0644 U+0644 U+0651 U+064E U+0647
    ("shadda_dagger", "اللّٰه"), // U+0627 U+0644 U+0644 U+0651 U+0670 U+0647
    ("plain", "الله"),         // U+0627 U+0644 U+0644 U+0647
];

/// One entry of the menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    /// A command or toggle: `radio` draws a dot instead of a check mark when `checked`.
    Entry {
        id: u32,
        text: String,
        checked: bool,
        radio: bool,
        enabled: bool,
    },
    Separator,
    Submenu {
        text: String,
        items: Vec<Item>,
        enabled: bool,
    },
}

/// What the menu needs to know besides the config.
#[derive(Clone, Copy, Debug)]
pub struct MenuState<'a> {
    pub arabic_mode: bool,
    /// The Arabic ⇄ Latin key as shown to the user ("Ctrl+Space"), if any.
    pub toggle_hint: Option<&'a str>,
    /// The TIP may write config.toml here (not in AppContainer apps, not on the secure desktop).
    pub can_write: bool,
    /// The Settings app may be started from here (same places).
    pub can_open_settings: bool,
    /// Arabic labels (Windows display language is Arabic).
    pub arabic_ui: bool,
}

fn entry(id: u32, text: impl Into<String>, checked: bool, radio: bool, enabled: bool) -> Item {
    Item::Entry {
        id,
        text: text.into(),
        checked,
        radio,
        enabled,
    }
}

/// The whole menu (docs/05 §6).
pub fn build(c: &Config, st: &MenuState) -> Vec<Item> {
    let ar = st.arabic_ui;
    let t = |en: &str, arabic: &str| -> String {
        if ar {
            arabic.to_string()
        } else {
            en.to_string()
        }
    };
    let w = st.can_write;
    // The key goes on the row it would switch to, so the menu also teaches the shortcut.
    let with_hint = |label: String, current: bool| match (st.toggle_hint, current) {
        (Some(k), false) => format!("{label}\t{k}"),
        _ => label,
    };
    let click = t("Click", "نقرة");
    let mut m = vec![
        entry(
            CMD_ARABIC,
            if st.arabic_mode {
                t("Arabic  ع", "عربي  ع")
            } else {
                // From Latin letters, a click on the icon comes back to Arabic.
                format!("{}\t{click}", t("Arabic  ع", "عربي  ع"))
            },
            st.arabic_mode,
            true,
            true,
        ),
        entry(
            CMD_LATIN,
            with_hint(t("Latin letters  A", "حروف لاتينية  A"), !st.arabic_mode),
            !st.arabic_mode,
            true,
            true,
        ),
        entry(
            CMD_WINDOWS_LATIN,
            if st.arabic_mode {
                format!(
                    "{}\t{click}",
                    t(
                        "Latin keyboard (Windows)",
                        "لوحة المفاتيح اللاتينية في ويندوز"
                    )
                )
            } else {
                t(
                    "Latin keyboard (Windows)",
                    "لوحة المفاتيح اللاتينية في ويندوز",
                )
            },
            false,
            false,
            true,
        ),
        Item::Separator,
    ];
    let profile = c.dialect_profile.as_str();
    m.push(Item::Submenu {
        text: t("Dialect", "اللهجة"),
        enabled: w,
        items: DIALECTS
            .iter()
            .enumerate()
            .map(|(i, (v, en, arabic))| {
                let checked = profile.eq_ignore_ascii_case(v)
                    || (i == 0 && !DIALECTS.iter().any(|d| profile.eq_ignore_ascii_case(d.0)));
                entry(CMD_DIALECT + i as u32, t(en, arabic), checked, true, w)
            })
            .collect(),
    });
    m.push(Item::Submenu {
        text: t("Typing", "الكتابة"),
        enabled: w,
        items: vec![
            entry(
                CMD_COMPLETIONS,
                t("Word completions", "اقتراح إكمال الكلمات"),
                c.predictive_completions,
                false,
                w,
            ),
            entry(
                CMD_JOIN_AL,
                t("Join «al» to the next word", "دمج «ال» مع الكلمة التالية"),
                c.article_joining,
                false,
                w,
            ),
            entry(
                CMD_PUNCTUATION,
                t("Arabic punctuation  ، ؛ ؟", "علامات ترقيم عربية  ، ؛ ؟"),
                c.arabic_punctuation,
                false,
                w,
            ),
            entry(
                CMD_EASTERN_NUMERALS,
                t("Eastern Arabic numerals  ٠١٢٣", "الأرقام المشرقية  ٠١٢٣"),
                c.numerals == "eastern",
                false,
                w,
            ),
            entry(
                CMD_REEDIT,
                t(
                    "Backspace reopens the last word",
                    "مسافة للخلف تعيد الكلمة للتعديل",
                ),
                c.reedit_backspace,
                false,
                w,
            ),
        ],
    });
    let mut diac: Vec<Item> = ALLAH_FORMS
        .iter()
        .enumerate()
        .map(|(i, (v, word))| entry(CMD_ALLAH + i as u32, *word, c.allah_form == *v, true, w))
        .collect();
    diac.push(Item::Separator);
    diac.push(entry(
        CMD_TANWEEN,
        t(
            "Automatic tanween (shukran → شكراً)",
            "تنوين الفتح التلقائي (شكراً، جداً)",
        ),
        c.adverbial_tanween,
        false,
        w,
    ));
    diac.push(entry(
        CMD_RELAXED_HAMZA,
        t(
            "Simple hamza (اكتب, not أكتب)",
            "همزة مخففة (اكتب بدل أكتب)",
        ),
        c.hamza == "relaxed",
        false,
        w,
    ));
    m.push(Item::Submenu {
        text: t("Diacritics", "التشكيل"),
        enabled: w,
        items: diac,
    });
    m.push(Item::Submenu {
        text: t("Learning", "التعلّم"),
        enabled: w,
        items: vec![
            entry(
                CMD_LEARNING,
                t("Learn from my choices", "التعلّم من اختياراتي"),
                c.learning_enabled,
                false,
                w,
            ),
            entry(
                CMD_STICKY,
                t("Put my last choice first", "تقديم آخر اختيار أولاً"),
                c.sticky_last_choice,
                false,
                w,
            ),
        ],
    });
    m.push(Item::Separator);
    let s = st.can_open_settings;
    m.push(entry(
        CMD_SHORTCUTS_PAGE,
        t("Typing shortcuts…", "اختصارات الكتابة…"),
        false,
        false,
        s,
    ));
    m.push(entry(
        CMD_SETTINGS,
        t("Settings…", "الإعدادات…"),
        false,
        false,
        s,
    ));
    m.push(Item::Separator);
    m.push(entry(
        CMD_HIDE,
        t("Hide this icon", "إخفاء هذه الأيقونة"),
        false,
        false,
        w,
    ));
    m
}

/// What a chosen command asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Switch Arabic (true) / Latin letters (false), in every app sharing the mode.
    Mode(bool),
    /// Switch this app to Windows' own Latin keyboard (`latin_layout`).
    WindowsLatin,
    /// Change config.toml with `apply`.
    Config,
    /// Start the Settings app, on this page if given.
    OpenSettings(Option<&'static str>),
}

pub fn action(cmd: u32) -> Option<Action> {
    Some(match cmd {
        CMD_ARABIC => Action::Mode(true),
        CMD_LATIN => Action::Mode(false),
        CMD_WINDOWS_LATIN => Action::WindowsLatin,
        CMD_SHORTCUTS_PAGE => Action::OpenSettings(Some("shortcuts")),
        CMD_SETTINGS => Action::OpenSettings(None),
        _ if apply(cmd, &mut Config::default()) => Action::Config,
        _ => return None,
    })
}

/// Apply a config command to `c` (toggles flip, radios set). Returns false for an id that is not one.
pub fn apply(cmd: u32, c: &mut Config) -> bool {
    match cmd {
        _ if (CMD_DIALECT..CMD_DIALECT + DIALECTS.len() as u32).contains(&cmd) => {
            c.dialect_profile = DIALECTS[(cmd - CMD_DIALECT) as usize].0.to_string();
        }
        CMD_COMPLETIONS => c.predictive_completions ^= true,
        CMD_JOIN_AL => c.article_joining ^= true,
        CMD_PUNCTUATION => c.arabic_punctuation ^= true,
        CMD_EASTERN_NUMERALS => {
            c.numerals = if c.numerals == "eastern" {
                "western"
            } else {
                "eastern"
            }
            .to_string()
        }
        CMD_REEDIT => c.reedit_backspace ^= true,
        _ if (CMD_ALLAH..CMD_ALLAH + ALLAH_FORMS.len() as u32).contains(&cmd) => {
            c.allah_form = ALLAH_FORMS[(cmd - CMD_ALLAH) as usize].0.to_string();
        }
        CMD_TANWEEN => c.adverbial_tanween ^= true,
        CMD_RELAXED_HAMZA => {
            c.hamza = if c.hamza == "relaxed" {
                "standard"
            } else {
                "relaxed"
            }
            .to_string()
        }
        CMD_LEARNING => c.learning_enabled ^= true,
        CMD_STICKY => c.sticky_last_choice ^= true,
        CMD_HIDE => c.tray_icon = false,
        _ => return false,
    }
    true
}

/// The icon's tooltip: product, current mode, and how to switch.
pub fn tooltip(arabic_mode: bool, toggle_hint: Option<&str>, arabic_ui: bool) -> String {
    // What a click does comes first, then the key for Latin letters without leaving Type3arabi.
    match (arabic_ui, arabic_mode, toggle_hint) {
        (false, true, Some(k)) => {
            format!("Type3arabi · Arabic (ع) · Click: Latin keyboard · {k}: Latin letters")
        }
        (false, true, None) => "Type3arabi · Arabic (ع) · Click: Latin keyboard".into(),
        (false, false, Some(k)) => format!("Type3arabi · Latin letters (A) · Click or {k}: Arabic"),
        (false, false, None) => "Type3arabi · Latin letters (A) · Click: Arabic".into(),
        (true, true, Some(k)) => {
            format!("اكتب عربي · عربي (ع) · نقرة: اللوحة اللاتينية · {k}: حروف لاتينية")
        }
        (true, true, None) => "اكتب عربي · عربي (ع) · نقرة: اللوحة اللاتينية".into(),
        (true, false, Some(k)) => format!("اكتب عربي · حروف لاتينية (A) · نقرة أو {k}: عربي"),
        (true, false, None) => "اكتب عربي · حروف لاتينية (A) · نقرة: عربي".into(),
    }
}

/// What a left click on the icon does: in Arabic, hand the app to Windows' Latin keyboard (the
/// writing direction, caret and language follow, Owner 2026-12-04); in Latin letters, back to Arabic.
pub fn left_click(arabic_mode: bool) -> Action {
    if arabic_mode {
        Action::WindowsLatin
    } else {
        Action::Mode(true)
    }
}

/// The Latin keyboard to hand over to, from the session's loaded keyboard layouts (raw HKLs):
/// English first (any English layout), else the first non-Arabic one. Windows' hidden US layout
/// under Arabic (0x04090401, the one Type3arabi runs on) is Arabic by language and never chosen.
/// `None` = the user has no Latin keyboard: Type3arabi then switches to Latin letters instead.
pub fn latin_layout(loaded: &[usize]) -> Option<usize> {
    const ARABIC: usize = 0x01;
    const ENGLISH: usize = 0x09;
    let latin = || loaded.iter().copied().filter(|h| h & 0x3FF != ARABIC);
    latin()
        .find(|h| h & 0x3FF == ENGLISH)
        .or_else(|| latin().next())
}

/// The Arabic ⇄ Latin key as shown in the menu, from `general.mode_toggle`.
pub fn toggle_hint(mode_toggle: &str) -> Option<String> {
    match mode_toggle {
        "none" | "" => None,
        "ShiftTap" => Some("Shift".into()),
        k => Some(k.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(can_write: bool, arabic_ui: bool) -> MenuState<'static> {
        MenuState {
            arabic_mode: true,
            toggle_hint: Some("Ctrl+Space"),
            can_write,
            can_open_settings: can_write,
            arabic_ui,
        }
    }

    fn find(items: &[Item], want: u32) -> Option<Item> {
        for it in items {
            match it {
                Item::Entry { id, .. } if *id == want => return Some(it.clone()),
                Item::Submenu { items, .. } => {
                    if let Some(x) = find(items, want) {
                        return Some(x);
                    }
                }
                _ => {}
            }
        }
        None
    }

    fn checked(items: &[Item], id: u32) -> bool {
        matches!(find(items, id), Some(Item::Entry { checked: true, .. }))
    }

    #[test]
    fn every_command_in_the_menu_does_something() {
        let menu = build(&Config::default(), &st(true, false));
        let mut ids = Vec::new();
        fn walk(items: &[Item], ids: &mut Vec<u32>) {
            for it in items {
                match it {
                    Item::Entry { id, .. } => ids.push(*id),
                    Item::Submenu { items, .. } => walk(items, ids),
                    Item::Separator => {}
                }
            }
        }
        walk(&menu, &mut ids);
        assert_eq!(ids.len(), 3 + 7 + 5 + 4 + 2 + 2 + 2 + 1);
        for id in ids {
            assert!(action(id).is_some(), "command {id} has no action");
        }
        assert_eq!(action(999), None);
    }

    #[test]
    fn menu_reflects_the_config_and_commands_round_trip() {
        let mut c = Config::default();
        let menu = build(&c, &st(true, false));
        assert!(checked(&menu, CMD_ARABIC) && !checked(&menu, CMD_LATIN));
        assert!(checked(&menu, CMD_DIALECT)); // auto
        assert!(checked(&menu, CMD_ALLAH)); // shadda (default)
        assert!(checked(&menu, CMD_COMPLETIONS) && !checked(&menu, CMD_EASTERN_NUMERALS));

        for cmd in [
            CMD_DIALECT + 1,
            CMD_EASTERN_NUMERALS,
            CMD_ALLAH + 3,
            CMD_RELAXED_HAMZA,
            CMD_STICKY,
            CMD_COMPLETIONS,
        ] {
            assert!(apply(cmd, &mut c));
        }
        assert_eq!(c.dialect_profile, "LEV");
        assert_eq!(c.numerals, "eastern");
        assert_eq!(c.allah_form, "plain");
        assert_eq!(c.hamza, "relaxed");
        assert!(!c.sticky_last_choice && !c.predictive_completions);
        // What the menu writes is what Settings and the engine read back.
        let back = Config::parse(&c.to_toml()).0;
        assert_eq!(back.to_toml(), c.to_toml());
        let menu = build(&back, &st(true, false));
        assert!(checked(&menu, CMD_DIALECT + 1) && !checked(&menu, CMD_DIALECT));
        assert!(checked(&menu, CMD_EASTERN_NUMERALS) && checked(&menu, CMD_ALLAH + 3));
        // Toggles flip back.
        apply(CMD_EASTERN_NUMERALS, &mut c);
        apply(CMD_RELAXED_HAMZA, &mut c);
        assert_eq!(
            (c.numerals.as_str(), c.hamza.as_str()),
            ("western", "standard")
        );
    }

    /// Regression (Owner 2026-12-04): a left click on ع gave Latin letters through Type3arabi, so the
    /// app kept Arabic's direction and caret. It must hand over to Windows' Latin keyboard.
    #[test]
    fn left_click_hands_over_to_the_windows_latin_keyboard() {
        assert_eq!(left_click(true), Action::WindowsLatin);
        assert_eq!(left_click(false), Action::Mode(true));
        let (us, fr, ar101, t3a_base, uk) = (
            0x0409_0409,
            0x040C_040C,
            0x0401_0401,
            0x0409_0401,
            0x0809_0809,
        );
        assert_eq!(latin_layout(&[fr, t3a_base, us]), Some(us)); // English first
        assert_eq!(latin_layout(&[fr, uk]), Some(uk)); // any English
        assert_eq!(latin_layout(&[ar101, fr]), Some(fr)); // else the first Latin one
        assert_eq!(latin_layout(&[ar101, t3a_base]), None); // Arabic only
    }

    #[test]
    fn hide_turns_the_icon_off() {
        let mut c = Config::default();
        assert!(c.tray_icon);
        assert_eq!(action(CMD_HIDE), Some(Action::Config));
        apply(CMD_HIDE, &mut c);
        assert!(!c.tray_icon);
        assert!(!Config::parse(&c.to_toml()).0.tray_icon);
    }

    #[test]
    fn sandboxed_apps_get_mode_switching_only() {
        let menu = build(&Config::default(), &st(false, false));
        for it in &menu {
            match it {
                Item::Entry {
                    id, enabled, text, ..
                } => assert_eq!(*enabled, *id <= CMD_WINDOWS_LATIN, "{text}"),
                Item::Submenu { enabled, text, .. } => assert!(!enabled, "{text}"),
                Item::Separator => {}
            }
        }
    }

    #[test]
    fn one_language_per_menu_and_the_key_on_the_other_mode() {
        let en = build(&Config::default(), &st(true, false));
        let ar = build(&Config::default(), &st(true, true));
        let Some(Item::Entry { text: latin, .. }) = find(&en, CMD_LATIN) else {
            panic!()
        };
        assert_eq!(latin, "Latin letters  A\tCtrl+Space");
        let Some(Item::Entry { text: windows, .. }) = find(&en, CMD_WINDOWS_LATIN) else {
            panic!()
        };
        assert_eq!(windows, "Latin keyboard (Windows)\tClick");
        let Some(Item::Entry { text: arabic, .. }) = find(&en, CMD_ARABIC) else {
            panic!()
        };
        assert_eq!(arabic, "Arabic  ع");
        let Some(Item::Entry { text, .. }) = find(&ar, CMD_SETTINGS) else {
            panic!()
        };
        assert_eq!(text, "الإعدادات…");
        assert!(!format!("{en:?}").contains("الإعدادات"));
        assert_eq!(
            tooltip(false, Some("Ctrl+Space"), false),
            "Type3arabi · Latin letters (A) · Click or Ctrl+Space: Arabic"
        );
        assert_eq!(
            tooltip(true, Some("Ctrl+Space"), false),
            "Type3arabi · Arabic (ع) · Click: Latin keyboard · Ctrl+Space: Latin letters"
        );
        assert_eq!(toggle_hint("ShiftTap").as_deref(), Some("Shift"));
        assert_eq!(toggle_hint("none"), None);
    }
}
