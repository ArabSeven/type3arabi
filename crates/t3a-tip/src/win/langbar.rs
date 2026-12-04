//! The input-indicator button (docs/02 §10, docs/05 §6): the ع / A mode icon Windows shows in the taskbar
//! next to the language while Type3arabi is the active keyboard. Left click switches Arabic ⇄ Latin; right
//! click opens the menu built by `traymenu` (mode, dialect, typing, diacritics, learning, Settings, hide).
//! `appearance.tray_icon = false` (the menu's last item, or Settings) removes it.
//!
//! Documented TSF mechanism only (no Shell_NotifyIcon, no hooks): one `ITfLangBarItemButton` with
//! `GUID_LBI_INPUTMODE` — since Windows 8 the input indicator ignores every other item — added through
//! `ITfLangBarItemMgr` and removed again, with the `GUID_TFCAT_TIPCAP_SYSTRAYSUPPORT` category registered
//! (dll.rs). Right clicks arrive as `OnClick(TF_LBI_CLK_RIGHT)` and the button shows its own popup menu, as
//! Microsoft's SampleIME and CorvusSKK do. Icons: `res/` (black-and-white IME icon style).

use crate::traymenu::{self, Action, Item, MenuState};
use crate::win::dll;
use crate::win::dll::CLSID_TYPE3ARABI_TIP;
use crate::win::guard::guard;
use crate::win::service::TextService;
use std::cell::RefCell;
use t3a_engine::Config;
use windows::core::{implement, w, IUnknown, Interface, Ref, BOOL, BSTR, GUID, PCWSTR};
use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG, HWND, POINT, RECT};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::UI::Input::KeyboardAndMouse::GetFocus;
use windows::Win32::UI::TextServices::{
    ITfLangBarItem, ITfLangBarItemButton, ITfLangBarItemButton_Impl, ITfLangBarItemSink,
    ITfLangBarItem_Impl, ITfMenu, ITfSource, ITfSource_Impl, TfLBIClick, GUID_LBI_INPUTMODE,
    TF_LANGBARITEMINFO, TF_LBI_CLK_LEFT, TF_LBI_CLK_RIGHT, TF_LBI_ICON, TF_LBI_STYLE_BTN_BUTTON,
    TF_LBI_STYLE_SHOWNINTRAY, TF_LBI_TEXT, TF_LBI_TOOLTIP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CheckMenuRadioItem, CreatePopupMenu, CreateWindowExW, DestroyMenu, DestroyWindow,
    GetMenuItemCount, GetMenuItemInfoW, GetSystemMetrics, LoadImageW, SetMenuItemInfoW,
    TrackPopupMenuEx, HICON, HMENU, IMAGE_ICON, LR_DEFAULTCOLOR, MENUITEMINFOW, MFT_RIGHTJUSTIFY,
    MFT_RIGHTORDER, MF_BYCOMMAND, MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING,
    MIIM_FTYPE, SM_CXSMICON, TPMPARAMS, TPM_LEFTALIGN, TPM_NONOTIFY, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, TPM_TOPALIGN, TPM_VERTICAL, WINDOW_EX_STYLE, WS_POPUP,
};

/// Icon resources embedded by build.rs.
const IDI_MODE_ARABIC: u16 = 102;
const IDI_MODE_LATIN: u16 = 103;
/// The one sink cookie this item hands out.
const SINK_COOKIE: u32 = 0x7433;

/// What the button needs from the text service; implemented by `TextService_Impl` (service.rs).
pub trait TrayOwner {
    fn tray_is_arabic(&self) -> bool;
    fn tray_set_arabic(&self, arabic: bool);
    /// Hand this app over to Windows' own Latin keyboard (traymenu::latin_layout).
    fn tray_windows_latin(&self);
    /// The config the menu shows, and the Arabic ⇄ Latin key as shown to the user.
    fn tray_config(&self) -> Option<(Config, Option<String>)>;
    /// False in sandboxed apps and on the secure desktop: no config writes, no process starts there.
    fn tray_can_write(&self) -> bool;
    /// Apply a config command of the menu (writes config.toml, applies it to this thread).
    fn tray_command(&self, cmd: u32);
    fn tray_open_settings(&self, page: Option<&str>);
    fn tray_secure(&self) -> bool;
}

/// Windows' display language is Arabic (the menu and tooltip follow it; one language at a time).
fn arabic_ui() -> bool {
    // T3A_TRAY_UI=ar|en: the harness's way to check both menus on one machine.
    match std::env::var("T3A_TRAY_UI").as_deref() {
        Ok("ar") => return true,
        Ok("en") => return false,
        _ => {}
    }
    // SAFETY: no preconditions.
    let lang = unsafe { GetUserDefaultUILanguage() };
    lang & 0x3ff == 0x01 // LANG_ARABIC (primary language id)
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[implement(ITfLangBarItemButton, ITfLangBarItem, ITfSource)]
pub struct ModeButton {
    /// The text service (cleared by `detach` when the item is removed, which breaks the reference cycle).
    owner: RefCell<Option<IUnknown>>,
    sink: RefCell<Option<ITfLangBarItemSink>>,
}

impl ModeButton {
    pub fn new(owner: IUnknown) -> Self {
        Self {
            owner: RefCell::new(Some(owner)),
            sink: RefCell::new(None),
        }
    }

    /// Run `f` with the text service, if still attached.
    fn with_owner<R>(&self, f: impl FnOnce(&dyn TrayOwner) -> R) -> Option<R> {
        let owner = self.owner.borrow().clone()?;
        let service = owner.cast_object_ref::<TextService>().ok()?;
        Some(f(service))
    }
}

impl ModeButton_Impl {
    /// Forget the text service and the sink (item removed or service deactivated).
    pub fn detach(&self) {
        self.owner.borrow_mut().take();
        self.sink.borrow_mut().take();
    }

    /// Ask the input indicator to re-read the icon and tooltip (after an Arabic ⇄ Latin switch).
    pub fn refresh(&self) {
        let sink = self.sink.borrow().clone();
        if let Some(sink) = sink {
            // SAFETY: plain COM call; no borrow is held (the indicator calls GetIcon back).
            unsafe {
                let _ = sink.OnUpdate(TF_LBI_ICON | TF_LBI_TOOLTIP | TF_LBI_TEXT);
            }
        }
    }

    fn arabic(&self) -> bool {
        self.with_owner(|o| o.tray_is_arabic()).unwrap_or(true)
    }

    fn label(&self) -> String {
        let hint = self
            .with_owner(|o| o.tray_config().and_then(|c| c.1))
            .flatten();
        traymenu::tooltip(self.arabic(), hint.as_deref(), arabic_ui())
    }

    fn select(&self, cmd: u32) {
        match traymenu::action(cmd) {
            Some(Action::Mode(arabic)) => {
                let _ = self.with_owner(|o| o.tray_set_arabic(arabic));
            }
            Some(Action::WindowsLatin) => {
                let _ = self.with_owner(|o| o.tray_windows_latin());
            }
            Some(Action::Config) => {
                let _ = self.with_owner(|o| o.tray_command(cmd));
            }
            Some(Action::OpenSettings(page)) => {
                let _ = self.with_owner(|o| {
                    if o.tray_can_write() {
                        o.tray_open_settings(page);
                    }
                });
            }
            None => {}
        }
    }

    /// The right-click menu. Owner window: the focused window of this thread, else a temporary
    /// invisible popup of our own (never a window of another thread).
    fn show_menu(&self, pt: &POINT, area: Option<RECT>) {
        let Some(Some((config, hint, arabic, can_write))) = self.with_owner(|o| {
            o.tray_config()
                .map(|(c, h)| (c, h, o.tray_is_arabic(), o.tray_can_write()))
        }) else {
            return;
        };
        let rtl = arabic_ui();
        let items = traymenu::build(
            &config,
            &MenuState {
                arabic_mode: arabic,
                toggle_hint: hint.as_deref(),
                can_write,
                can_open_settings: can_write,
                arabic_ui: rtl,
            },
        );
        // SAFETY: menus and (maybe) a window created and destroyed on this thread; NUL-terminated strings
        // that outlive each call.
        unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return;
            };
            fill(menu, &items, rtl);
            let mut temp: Option<HWND> = None;
            let mut owner = GetFocus();
            if owner.is_invalid() {
                if let Ok(h) = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("STATIC"),
                    PCWSTR::null(),
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    None,
                    None,
                    Some(dll::module_handle()),
                    None,
                ) {
                    owner = h;
                    temp = Some(h);
                }
            }
            if !owner.is_invalid() {
                let params = area.map(|r| TPMPARAMS {
                    cbSize: std::mem::size_of::<TPMPARAMS>() as u32,
                    rcExclude: r,
                });
                // Arabic is right to left through the items' MFT_RIGHTORDER (fill); TPM_LAYOUTRTL or
                // a mirrored owner on top of it would mirror the menu back to left to right.
                let flags = TPM_LEFTALIGN
                    | TPM_TOPALIGN
                    | TPM_VERTICAL
                    | TPM_NONOTIFY
                    | TPM_RETURNCMD
                    | TPM_RIGHTBUTTON;
                let cmd = TrackPopupMenuEx(
                    menu,
                    flags.0,
                    pt.x,
                    pt.y,
                    owner,
                    params.as_ref().map(|p| p as *const TPMPARAMS),
                );
                if cmd.as_bool() {
                    self.select(cmd.0 as u32);
                }
            }
            let _ = DestroyMenu(menu); // destroys the submenus too
            if let Some(h) = temp {
                let _ = DestroyWindow(h);
            }
        }
    }
}

/// Append `items` to `menu` (submenus recursively).
///
/// # Safety
/// `menu` is a live menu handle owned by this thread.
unsafe fn fill(menu: HMENU, items: &[Item], rtl: bool) {
    for it in items {
        match it {
            Item::Separator => {
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            }
            Item::Entry {
                id,
                text,
                checked,
                radio,
                enabled,
            } => {
                let t = wide(text);
                let mut flags = MF_STRING;
                if *checked && !*radio {
                    flags |= MF_CHECKED;
                }
                if !*enabled {
                    flags |= MF_GRAYED;
                }
                let _ = AppendMenuW(menu, flags, *id as usize, PCWSTR(t.as_ptr()));
                if *checked && *radio {
                    // A radio bullet instead of a check mark.
                    let _ = CheckMenuRadioItem(menu, *id, *id, *id, MF_BYCOMMAND.0);
                }
            }
            Item::Submenu {
                text,
                items,
                enabled,
            } => {
                let Ok(sub) = CreatePopupMenu() else {
                    continue;
                };
                fill(sub, items, rtl);
                let t = wide(text);
                let mut flags = MF_STRING | MF_POPUP;
                if !*enabled {
                    flags |= MF_GRAYED;
                }
                if AppendMenuW(menu, flags, sub.0 as usize, PCWSTR(t.as_ptr())).is_err() {
                    let _ = DestroyMenu(sub);
                }
            }
        }
    }
    if rtl {
        // Arabic: items read and submenus cascade right to left (AppendMenuW ignores MFT_RIGHTORDER).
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
}

impl ITfLangBarItem_Impl for ModeButton_Impl {
    fn GetInfo(&self, pinfo: *mut TF_LANGBARITEMINFO) -> windows::core::Result<()> {
        guard(Err(E_FAIL.into()), || {
            if pinfo.is_null() {
                return Err(E_INVALIDARG.into());
            }
            let mut info = TF_LANGBARITEMINFO {
                clsidService: CLSID_TYPE3ARABI_TIP,
                guidItem: GUID_LBI_INPUTMODE,
                dwStyle: TF_LBI_STYLE_BTN_BUTTON | TF_LBI_STYLE_SHOWNINTRAY,
                ulSort: 0,
                szDescription: [0; 32],
            };
            for (d, c) in info
                .szDescription
                .iter_mut()
                .zip("Type3arabi".encode_utf16())
            {
                *d = c;
            }
            // SAFETY: the caller passes a writable TF_LANGBARITEMINFO (checked non-null above).
            unsafe { pinfo.write(info) };
            Ok(())
        })
    }
    fn GetStatus(&self) -> windows::core::Result<u32> {
        guard(Ok(0), || Ok(0))
    }
    fn Show(&self, _fshow: BOOL) -> windows::core::Result<()> {
        Ok(())
    }
    fn GetTooltipString(&self) -> windows::core::Result<BSTR> {
        guard(Err(E_FAIL.into()), || Ok(BSTR::from(self.label())))
    }
}

impl ITfLangBarItemButton_Impl for ModeButton_Impl {
    fn OnClick(
        &self,
        click: TfLBIClick,
        pt: &POINT,
        prcarea: *const RECT,
    ) -> windows::core::Result<()> {
        guard(Ok(()), || {
            if click == TF_LBI_CLK_LEFT {
                // ع → Windows' Latin keyboard; A (Latin letters) → Arabic (traymenu::left_click).
                let _ = self.with_owner(|o| match traymenu::left_click(o.tray_is_arabic()) {
                    Action::WindowsLatin => o.tray_windows_latin(),
                    Action::Mode(arabic) => o.tray_set_arabic(arabic),
                    _ => {}
                });
            } else if click == TF_LBI_CLK_RIGHT {
                // SAFETY: the area pointer is null or points to a RECT for the duration of the call.
                let area = unsafe { prcarea.as_ref().copied() };
                self.show_menu(pt, area);
            }
            Ok(())
        })
    }
    fn InitMenu(&self, _pmenu: Ref<'_, ITfMenu>) -> windows::core::Result<()> {
        // TF_LBI_STYLE_BTN_BUTTON: the menu is shown from OnClick (right click), not through ITfMenu.
        Ok(())
    }
    fn OnMenuSelect(&self, wid: u32) -> windows::core::Result<()> {
        guard(Ok(()), || {
            self.select(wid);
            Ok(())
        })
    }
    fn GetIcon(&self) -> windows::core::Result<HICON> {
        guard(Err(E_FAIL.into()), || {
            let id = if self.arabic() {
                IDI_MODE_ARABIC
            } else {
                IDI_MODE_LATIN
            };
            // 16 px at 96 DPI (scaled with the system DPI), 20 px on the secure desktop (IME guidelines).
            let secure = self.with_owner(|o| o.tray_secure()).unwrap_or(false);
            // SAFETY: GetSystemMetrics has no preconditions.
            let small = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16);
            let size = if secure { small * 5 / 4 } else { small };
            // SAFETY: loads an icon resource of this DLL; a new (non-shared) icon, which the caller
            // destroys, as ITfLangBarItemButton::GetIcon requires.
            let h = unsafe {
                LoadImageW(
                    Some(dll::module_handle()),
                    PCWSTR(id as usize as *const u16),
                    IMAGE_ICON,
                    size,
                    size,
                    LR_DEFAULTCOLOR,
                )
            }?;
            Ok(HICON(h.0))
        })
    }
    fn GetText(&self) -> windows::core::Result<BSTR> {
        guard(Err(E_FAIL.into()), || Ok(BSTR::from(self.label())))
    }
}

impl ITfSource_Impl for ModeButton_Impl {
    fn AdviseSink(&self, riid: *const GUID, punk: Ref<'_, IUnknown>) -> windows::core::Result<u32> {
        guard(Err(E_FAIL.into()), || {
            // SAFETY: riid is a valid GUID pointer supplied by the caller.
            if riid.is_null() || unsafe { *riid } != ITfLangBarItemSink::IID {
                return Err(windows::Win32::System::Ole::CONNECT_E_CANNOTCONNECT.into());
            }
            let sink: ITfLangBarItemSink = punk.ok()?.cast()?;
            *self.sink.borrow_mut() = Some(sink);
            Ok(SINK_COOKIE)
        })
    }
    fn UnadviseSink(&self, dwcookie: u32) -> windows::core::Result<()> {
        guard(Ok(()), || {
            if dwcookie != SINK_COOKIE {
                return Err(windows::Win32::System::Ole::CONNECT_E_NOCONNECTION.into());
            }
            self.sink.borrow_mut().take();
            Ok(())
        })
    }
}

/// `ITfLangBarItem` for `ITfLangBarItemMgr::AddItem` / `RemoveItem`.
pub fn as_item(button: &ITfLangBarItemButton) -> Option<ITfLangBarItem> {
    button.cast().ok()
}
