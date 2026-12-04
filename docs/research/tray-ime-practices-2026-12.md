# Tray / input-indicator practices for Windows IMEs (research, 2026-12)

Question: how should Type3arabi show and switch its Arabic ⇄ Latin mode from the taskbar, and how can an
icon help a user reach Type3arabi from another keyboard? Prompted by GitHub issue #1 and the Owner's report
that left-clicking the ⁧ع⁩ icon showed "A" while typing stayed Arabic.

Confidence labels: **[doc]** = Microsoft documentation; **[code]** = read in the product's source;
**[product doc]** = vendor help page; **[forum]** = user report; **[inference]** = our reasoning from the
above, not verified on a machine; **[unverified]** = could not find a source.

---

## 1. Where IMEs show their mode (Windows 8 / 10 / 11)

### 1.1 What Microsoft requires

- **[doc]** "There is no language bar to host IME icons. Instead, an Input Indicator shows on the system tray
  that indicates the current input option." The indicator shows the IME *branding* icon plus **one** mode icon
  "for users to perform the most commonly used IME mode switch, like turning the IME on or off."
  The IME passes that mode icon "to the Input Indicator by using GUID_LBI_INPUTMODE".
  Source: *Input Method Editor (IME) requirements*, Microsoft Learn (updated 2026-10-02),
  https://learn.microsoft.com/en-us/windows/apps/develop/input/input-method-editor-requirements
- **[doc]** Same page: icons are black-and-white glyphs, ICO stored in the DLL/EXE (not a loose .ico), sizes
  16/20/24/32/40/48 px with alpha; the mode icon is 16x16 in the tray and **20x20 on the UAC secure desktop**
  (so the indicator is expected to work on the secure desktop too).
- **[doc]** "Don't use sticky windows … IME windows should appear only when needed, and they shouldn't be visible
  all the time." (same page). This is aimed at candidate/IME windows, but it is the clearest Microsoft statement
  against always-on IME UI.
- **[doc]** `TF_LANGBARITEMINFO.guidItem`: "Starting with Windows 8, this value should be GUID_LBI_INPUTMODE (or the
  language bar item will be ignored)."
  https://learn.microsoft.com/windows/win32/api/ctfutb/ns-ctfutb-tf_langbariteminfo
- **[doc]** Windows 8 cookbook: "If you click the IME branding icon, you can switch input methods. If you click the
  IME mode icon, you can switch to a different IME mode." An IME that relied on the language bar in Windows 7
  "must be changed in order to show its branding icon and mode icon in the input indicator".
  https://learn.microsoft.com/en-us/windows/win32/w8cookbook/third-party-input-method-editors
- **[doc]** The legacy floating "desktop language bar" still exists as an opt-in (Settings → Typing → Advanced
  keyboard settings → "Use the desktop language bar when it's available"); it is off by default and not a
  place to design for.

### 1.2 What real products do

| Product | Mode indicator | Own Shell_NotifyIcon tray icon? | Source |
|---|---|---|---|
| Microsoft Japanese / Pinyin / Korean IMEs | One mode glyph (あ/A, 中/英, 가/A) in the input indicator; right-click menu | No | [product doc] MS support pages (see §5) |
| SampleIME (Microsoft sample) | `GUID_LBI_INPUTMODE` button bound to `GUID_COMPARTMENT_KEYBOARD_OPENCLOSE`; click flips the compartment | No | [code] Windows-classic-samples `SampleIME/CompositionProcessorEngine.cpp`, `LanguageBar.cpp` |
| CorvusSKK | `GUID_LBI_INPUTMODE` button (Win 8+) + legacy menu button; left click toggles OPENCLOSE, right click shows `TrackPopupMenuEx` menu from the TIP | No | [code] `imcrvtip/LanguageBar.cpp`, `Compartment.cpp` |
| Mozc / Google Japanese Input | `GUID_LBI_INPUTMODE` item ("For Windows 8"); click mimics MS-IME 2012 (close if open, else Hiragana) | No | [code] `src/win32/tip/tip_lang_bar.cc`, `tip_text_service.cc` |
| Rime / Weasel | Language-bar button (left click = ascii mode toggle, menu via TrayCommand IPC to the server) **and** an optional server tray icon, `display_tray_icon: false` **by default** | Optional, off | [code] weasel commit 2b66039; `output/data/weasel.yaml` |
| Keyman for Windows | Keyman engine runs its own tray icon ("Keyman Engine x86") with a keyboard-picker menu | Yes, always | [product doc] help.keyman.com tray-menu, make-taskbar-icon-visible |

Takeaway: every TSF IME we checked uses `GUID_LBI_INPUTMODE` for *mode*. A separate notification-area icon
is the exception (Keyman, whose engine predates TSF profiles; Weasel ships it off by default).

---

## 2. Mode scope: per app, per thread, or global?

- **[doc]** Compartment scopes: `GUID_COMPARTMENT_KEYBOARD_OPENCLOSE` and `…INPUTMODE_CONVERSION` are
  "specific to a thread manager object" (per thread). Separately, "The global compartment enables clients to
  share data across processes", obtained with `ITfThreadMgr::GetGlobalCompartment`; `ITfCompartmentEventSink`
  works on any compartment.
  https://learn.microsoft.com/en-us/windows/win32/tsf/predefined-compartments ,
  https://learn.microsoft.com/en-us/windows/win32/tsf/compartments
- **[doc]** Windows 8 changed input switching from per-thread to **per-user** by default: "when the input language
  or IME mode is changed in one app, it applies on other apps when the focus is on the app … if users change
  the Korean IME mode to AlphaNumeric mode in a Notepad file, and then opens another Notepad file, it too will
  open in AlphaNumeric mode." The opt-out is the checkbox **"Let me set (use) a different input method for each
  app window"** (today: Settings → Time & language → Typing → Advanced keyboard settings; off by default).
  The same page: Microsoft's Japanese IME is an exception and "keeps conversion modes … per application."
  https://learn.microsoft.com/en-us/previous-versions/hh994466(v=vs.85)
- **[code]** SampleIME, CorvusSKK and Mozc all keep the on/off state in the **standard thread compartment
  `GUID_COMPARTMENT_KEYBOARD_OPENCLOSE`**, not in a private flag and not in a global compartment. None of the
  three calls `GetGlobalCompartment`.
- **[inference]** The per-user behaviour above is how those IMEs get a "same mode everywhere" experience: Windows
  carries the standard OPENCLOSE state to the newly focused thread. The exact mechanism (msctf/ctfmon syncing the
  compartment on focus) is not documented; we infer it from the doc's Korean-IME example plus the fact that these
  IMEs store nothing else. **Type3arabi currently keeps `arabic_mode` as a private per-`TextService` field
  (`crates/t3a-tip/src/win/service.rs`), so it gets none of this propagation.**
- **[code]** Weasel offers both: per-app defaults (`app_options: cmd.exe: ascii_mode: true`) and
  `global_ascii: false` ("use global ascii status") — i.e. per-app by default, global as an option. Its server
  process holds state, so "global" needs no compartment. Weasel PR #1889 (open) shows that external tools
  writing OPENCLOSE/CONVERSION expect IMEs to obey those compartments, and that Win11 needs `TF_GetThreadMgr`
  and a real client id for `OnChange` to fire.
- **[code]** Mozc has a `use_global_mode` config flag; input scope (URL, password, digits) overrides the mode per
  field (`tip_input_mode_manager.cc`).
- **[product doc]** Keyman 9 had "Select keyboard layout for all applications"; on Windows 8+ the checkbox is
  greyed out "because these versions of Windows have this functionality built in" (help.keyman.com kb/89 and
  9.0 options tab).

User complaints (direction matters: users complain both ways):
- **[forum]** Microsoft Q&A 2025: Japanese IME "keeps reverting to romaji" when switching apps or Excel cells,
  "for over 10 years". https://learn.microsoft.com/en-us/answers/a/7977709
- **[forum]** RWS community: Microsoft Pinyin flipping to English inside one app while the tray still showed 中 —
  the *icon disagreeing with reality* was the main pain. https://community.rws.com/product-groups/trados-portfolio/f/1-general/42331
- **[forum]** Q&A: "Let me set a different input method for each app window doesn't work" after updates.
  https://learn.microsoft.com/en-us/answers/questions/2154765
- Issue #1 (ours): per-app memory of Arabic/Latin confused the reporter.

Conclusion: the dominant expectation on Windows 8+ is **one mode that follows the user**, with per-app memory
as an opt-in. Microsoft's Japanese IME is the documented outlier and attracts complaints for it.

---

## 3. Clicking the input-indicator icon: pitfalls

- **[doc]** `ITfLangBarItemButton::OnClick(click, pt, prcArea)` gives the button, cursor point and button rect in
  screen coordinates. Microsoft does **not** document which thread/process receives the call.
  https://learn.microsoft.com/en-us/windows/win32/api/ctfutb/nf-ctfutb-itflangbaritembutton-onclick
- **[product doc]** Keyman, about its own tray icon in the overflow flyout: selecting a keyboard there "causes it to
  change the keyboard for the taskbar, not for your active application", and switching back to the app turns
  the keyboard off again. https://help.keyman.com/products/desktop/14.0/troubleshooting/hidden
  This is the best public description of the focus trap: clicking taskbar UI makes explorer (the taskbar) the
  focused thread, and anything applied to "the focused thread" lands there.
- **[inference]** Owner's symptom (icon turns "A", app still types Arabic) matches that trap: the TIP instance
  loaded in explorer's taskbar thread received the click, flipped *its own* private flag, and the indicator
  then showed explorer's state. When focus returned, the app's thread still had `arabic_mode = true`.
  Needs one confirming log line (thread id / process name in `OnClick`, no user text) before fixing.
- **[code + inference]** SampleIME/CorvusSKK do nothing special on click: they flip the **standard OPENCLOSE
  compartment** and rely on Windows' per-user propagation (§2) to carry the change back to the app. A private
  flag cannot ride that mechanism. Two documented ways out:
  1. store Arabic/Latin in `GUID_COMPARTMENT_KEYBOARD_OPENCLOSE` (thread compartment, like every reference
     IME) and react in `ITfCompartmentEventSink::OnChange`; or
  2. store it in a Type3arabi-owned GUID in the **global compartment** (`GetGlobalCompartment`) with an event
     sink in each TIP instance — works across processes by definition, independent of Windows' per-user switch.
  Option 1 also makes external tools (AutoHotkey/im-select-style, Weasel #1889) and the touch keyboard's IME
  on/off key work. Option 2 is the only one that stays global if the user ticks "different input method for each
  app window". **[unverified]** whether global compartments are readable from AppContainer (sandboxed) processes;
  test before relying on it, keep the per-thread state as fallback.
- **[code]** Right-click menus are shown by the TIP itself (`TrackPopupMenuEx` with `TPM_RETURNCMD` in CorvusSKK)
  from `OnClick(TF_LBI_CLK_RIGHT)` — i.e. inside whatever process got the click, which may be explorer. Any menu
  action must therefore write shared state (config file / global compartment), never "this thread only".
- **[code]** Mozc's click rule: if open → close; if closed → go to the default native mode (Hiragana), to match
  MS-IME 2012. A click always produces a visible, predictable state.

---

## 4. Always-visible tray icons from a companion process

- **[doc]** Notification-area guidance: icons go to the **overflow** by default; "Only the user can promote an icon
  from the overflow"; "The user should have the final say … Before installing a non-transient icon in the
  notification area, the user should be asked for permission. They should also be given the option (normally
  through its shortcut menu) to remove the icon." Also: the notification area "is not intended for quick
  program or command access." https://learn.microsoft.com/en-us/windows/win32/shell/notification-area
- **[product doc]** Keyman needs a dedicated help page, "Make the Keyman icon visible", telling Windows 11 users to
  toggle "Keyman Engine x86" under Taskbar settings → Other system tray icons.
  https://help.keyman.com/windows/basic/make-taskbar-icon-visible
- **[forum]** Windows 11 resets an app's tray visibility to hidden when an update changes the executable path
  (MSIX/versioned installs); no official way to persist it.
  https://learn.microsoft.com/en-us/answers/questions/5600219
- **[code]** Weasel ships its server tray icon **off** (`display_tray_icon: false`).
- Clutter: we found no large body of complaints specifically about IME tray icons; the signal is indirect
  (Weasel default off, Microsoft "ask permission", Keyman's unhide page). **[unverified]** as a user preference.

Switching *to* Type3arabi from another keyboard (the part the input indicator cannot do, because our mode icon
only exists while we are the active keyboard):
- **[doc]** `ActivateKeyboardLayout` "only affects the layout for the current process or thread"
  (`KLF_SETFORPROCESS` for the whole process). It cannot target another process directly.
  https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-activatekeyboardlayout
- **[doc]** `ITfInputProcessorProfileMgr::ActivateProfile` flags: `TF_IPPMF_FORPROCESS` ("all threads in the
  process"), **`TF_IPPMF_FORSESSION` ("all threads in the current desktop")**, `TF_IPPMF_DONTCARECURRENTINPUTLANGUAGE`.
  https://learn.microsoft.com/en-us/windows/win32/api/msctf/nf-msctf-itfinputprocessorprofilemgr-activateprofile
  **[unverified]** behaviour of FORSESSION from a background companion on Windows 11 — test.
- **[doc]** Per-user switching (§2): a language change made in the focused thread "applies on other apps when the
  focus is on the app". **[inference]** So a companion tray icon could switch the keyboard in *its own* thread
  (it has focus while its menu is open) and Windows carries the change to the app when focus returns — but Keyman's
  note (§3) shows this does not hold for state that is not a Windows input profile, and it breaks when the
  per-app checkbox is on. Must be tested on the Owner's Windows 11 build.
- Current Type3arabi hotkey (`crates/t3a-hotkey/src/main.rs`) posts `WM_INPUTLANGCHANGEREQUEST` to the
  foreground window. From a tray click the foreground window is the taskbar, so the same call would switch
  the taskbar, not the app (Keyman's trap). Remembering "the last non-shell foreground window" needs either
  polling or `SetWinEventHook`; the latter is a hook in spirit and conflicts with R5's "No hooks" note in that
  file. Avoid.
- Windows' own path already exists: clicking the language abbreviation in the input indicator, or Win+Space,
  lists all keyboards. Issue #1's real pain is *cycling through many keyboards*, which the existing Ctrl+Alt+A
  hotkey solves directly — if users know it exists.

---

## 5. Menu contents

- **[product doc]** Microsoft Japanese IME right-click: input modes (Hiragana, Katakana, alphanumeric…), IME pad,
  **Add word**, **Settings**, **IME toolbar**, **Send feedback** (Microsoft Japanese IME support page; Simplified
  Chinese page lists IME toolbar / Settings / Send feedback).
  https://support.microsoft.com/en-us/windows/microsoft-japanese-ime-da40471d-6b91-4042-ae8b-713a96476916 ,
  https://support.microsoft.com/en-au/windows/microsoft-simplified-chinese-ime-9b962a3b-2fa4-4f37-811c-b1886320dd72
- **[code]** CorvusSKK: six input modes as radio items, Caps/Kana/Private toggles, Settings, Cancel — about 11 items,
  Japanese labels only. Mozc: modes + tools (dictionary, word register, settings) + help; tools are **separate
  processes** spawned by the TIP.
- **[product doc]** Keyman tray: keyboard list on the left; On-Screen Keyboard, Font Helper, Character Map, Text
  Editor, Configuration, Help, Exit on the right.
- Problems seen:
  - settings that silently apply to one app/thread only (Keyman overflow trap; Pinyin icon vs reality);
  - icon not matching actual mode (RWS Pinyin report);
  - **mode-change pop-ups**: MS Japanese IME's centre-screen あ/A notification (Win10 1703+) is useful for state but
    widely turned off because it appears on every window switch, including during screen sharing
    (@IT 2019, https://atmarkit.itmedia.co.jp/ait/articles/1902/12/news024.html ; HP JP FAQ);
  - Microsoft keeps menu labels in the Windows display language only; we found no bilingual IME menus
    **[unverified]** as a user complaint, but CorvusSKK/MS IME practice is single-language.
- Store / sandboxed apps: **[doc]** the IME runs under the app's AppContainer rules ("If you try to circumvent app
  container security rules, your IME may be treated as malware and blocked"), so menu actions that write files
  or launch processes from a sandboxed host must be disabled or routed elsewhere.

---

## 6. First-run discoverability

- **[doc]** Notification guidance: notifications are interruptions, respect "quiet time" (first hour after first
  sign-in), must be ignorable, title ≤ 48 chars, body ≤ 200 chars (notification-area page above).
- **[doc]** Standard tray tooltips are "preferred" and "recommended" (same page). The input-indicator item's
  tooltip comes from `ITfLangBarItem::GetTooltipString` — free, passive teaching surface.
- **[product doc]** Microsoft's IMEs teach keys in Settings / help tables, not with pop-ups; the only active
  teaching UI (centre-screen mode flash) is the one users disable (§5).
- **[code]** Weasel shows short `show_notifications` toasts (1.2 s) on mode/schema changes, user-configurable.
- **[product doc]** Keyman relies on a Getting Started screen and help pages.
- **[unverified]** Yamli (web) uses an on-page on/off control; Microsoft Maren (2009) used the language bar. We could
  not retrieve primary sources for their toggle UX.

---

## Recommended standards for Type3arabi

1. **Mode lives in the input indicator only.** Keep the single `GUID_LBI_INPUTMODE` button (⁧ع⁩ / A), black-and-white
   ICO in the DLL, 16–48 px incl. 20 px for the secure desktop. Do not add a second always-on mode icon.
   (§1.1 IME requirements; §1.2 every TSF IME surveyed.)
2. **Mode is global per user by default.** Store Arabic/Latin in `GUID_COMPARTMENT_KEYBOARD_OPENCLOSE`
   (Arabic = open) and react via `ITfCompartmentEventSink`, so Windows' per-user switch carries it across apps
   and external tools/touch keyboard work. If testing shows propagation is not reliable, add a Type3arabi GUID
   in the global compartment as the source of truth. A per-app memory may exist only as an opt-in setting.
   (§2 Win8 per-user doc; SampleIME/CorvusSKK/Mozc code; Weasel `global_ascii`; issue #1; Japanese-IME complaints.)
   *Locked-decision check:* this changes TIP state handling, not a locked decision; record as Agent decision.
3. **A click changes the mode of the app the user is typing in, never only the taskbar's.** Left click = toggle via
   the shared state of rule 2; never flip a thread-private flag in `OnClick`. Before fixing, log (no text, R8)
   which process receives `OnClick` to confirm the explorer-thread hypothesis. (§3 Keyman trap; Owner report.)
4. **The icon must always tell the truth.** Repaint from `OnChange`/`OnSetFocus`, not from the click handler's own
   assumption. (§2 RWS Pinyin complaint.)
5. **Tooltip teaches the keys, passively.** Tooltip text: current mode + the toggle key (e.g. "Arabic — Ctrl+Space
   for Latin") and, in the companion, the Ctrl+Alt+A hotkey. No recurring pop-ups; at most one first-run toast,
   outside quiet time, ignorable, ≤ 48/200 chars, never shown again after dismissal. Do not copy the MS-IME
   centre-screen flash. (§6 notification guidance; §5 あ/A complaints.)
6. **Reaching Type3arabi from another keyboard = hotkey first, optional companion icon second.**
   The Ctrl+Alt+A hotkey stays the primary path (§4). A companion `Shell_NotifyIcon` icon (from t3a-hotkey, which
   already runs at sign-in) is acceptable only if: it is **opt-in or asked once** at first run with a "Remove
   icon" item in its own menu; its tooltip names the hotkey; and its click switches via a method proven to reach
   the app the user returns to (`ActivateProfile` with `TF_IPPMF_FORSESSION`, or own-thread activation relying on
   per-user switching) — **verified on Windows 11 before shipping**. Never `WM_INPUTLANGCHANGEREQUEST` to
   `GetForegroundWindow()` from a tray click (it is the taskbar), and no `SetWinEventHook`/hooks to track the
   previous window (R5). Expect it to start hidden in the overflow; the help page must say how to pin it.
   (§4 notification-area doc, Keyman unhide page and overflow trap, Win11 reset-after-update, ActivateProfile flags.)
7. **Menu limits.** Right-click menu ≤ ~10 top-level items: mode (Arabic/Latin radio), dialect, the few typing
   toggles users change often, Settings…, Help/shortcuts, Hide icon. Everything else belongs in Settings. Every
   menu change writes shared config and applies to all apps, never "this app only".
   (§5 MS IME/CorvusSKK/Keyman menus; §3 menu runs in the clicked process.)
8. **One label language.** Menu and tooltip follow the Windows display language (Arabic UI → Arabic labels with RTL
   menu flags, otherwise English); no bilingual strings. Brand per AGENTS.md: "Type3arabi" / «⁧اكتب عربي⁩».
   (§5 Microsoft/CorvusSKK practice.)
9. **Opt-out everywhere.** "Hide icon" in the menu and Settings for the indicator item; a separate switch for any
   companion icon; first-run toast can be disabled. (§4 "user should have the final say".)
10. **Sandboxed and secure contexts.** In AppContainer hosts: menu items that write files or start processes are
    greyed (mode toggle still works); on the secure desktop (`TF_TMAE_SECUREMODE`): show the mode icon (Windows
    expects the 20 px icon there) but offer only the mode toggle — no Settings launch, no config writes, no learning
    (R9). (§1.1, §5 AppContainer doc.)
11. **Do not:** use the legacy floating language bar; add non-`GUID_LBI_INPUTMODE` items expecting them to show;
    write the default-input-method registry (R6, IME requirements); force a tray icon visible or nag users to pin
    it; show a toast on every mode change or window switch; make the companion process mandatory for typing;
    use any network or telemetry for any of this (R5, R10).

Open items to verify on the Owner's Windows 11 machine (unverified above):
- which process/thread receives `OnClick` for the indicator button (log line);
- whether OPENCLOSE written in explorer's TIP instance reaches the app on focus return (per-user switch);
- global compartment reads/writes from an AppContainer host (e.g. Calculator, Store app);
- `ActivateProfile(..., TF_IPPMF_FORSESSION)` from the background companion on Windows 11, with and without
  "Let me use a different input method for each app window".
