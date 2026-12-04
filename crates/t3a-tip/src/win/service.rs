//! The TSF text service (docs/02 §3–§12).
//!
//! Re-entrancy rule (docs/02 §3): all state lives in one `RefCell<State>` that is borrowed only for
//! short stretches containing no TSF calls. Every borrow is a `try_borrow*`, so an unexpected
//! re-entry degrades to "key not eaten" instead of a panic. Document changes happen only inside
//! edit sessions (`DocOp` + `apply`), which read and write state the same way.

use crate::anchor;
use crate::ids::{GUID_COMPARTMENT_MODE, GUID_PRESERVED_TOGGLE};
use crate::keyrouter::{
    classify, classify_scopes, shift_tap, Action, ContextMode, Decision, Key, KeyMap, Popup,
    RouterState, ScopeClass, Toggle,
};
use crate::win::compose::EditSession;
use crate::win::context::{evaluate_context_mode, input_scopes};
use crate::win::display::{
    DisplayAttributeInfo, EnumDisplayAttributeInfo, GUID_ATTR_INPUT, GUID_ATTR_TASHKEEL,
};
use crate::win::dll::{self, add_object, release_object};
use crate::win::guard::{guard, is_disabled};
use crate::win::keys::translate_key;
use crate::win::langbar::{self, ModeButton, TrayOwner};
use std::cell::{Cell, RefCell};
use std::mem::ManuallyDrop;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use t3a_engine::normalize::InputChar;
use t3a_engine::session::{CandidateKind, CommitHow, Session, Trailing};
use t3a_engine::{
    Config, Engine, NoUser, SelectMode, TashkeelAction, TashkeelCmd, TashkeelEditor, UserScorer,
    UserStore,
};
use t3a_ui::{
    Footer, ListModel, PopupEvent, PopupModel, PopupWindow, Row, RowMarker, TashkeelModel,
};
use windows::core::{implement, Interface, BOOL, GUID};
use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG, HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{ClientToScreen, MonitorFromPoint, MONITOR_DEFAULTTONULL};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, GetKeyboardLayoutList, HKL, VK_SPACE};
use windows::Win32::UI::TextServices::{
    CLSID_TF_CategoryMgr, IEnumTfDisplayAttributeInfo, ITfCategoryMgr, ITfCompartment,
    ITfCompartmentEventSink, ITfCompartmentEventSink_Impl, ITfComposition, ITfCompositionSink,
    ITfCompositionSink_Impl, ITfContext, ITfContextComposition, ITfContextView,
    ITfDisplayAttributeInfo, ITfDisplayAttributeProvider, ITfDisplayAttributeProvider_Impl,
    ITfDocumentMgr, ITfEditRecord, ITfEditSession, ITfFnConfigure, ITfFnConfigure_Impl,
    ITfFunction_Impl, ITfInsertAtSelection, ITfKeyEventSink, ITfKeyEventSink_Impl, ITfKeystrokeMgr,
    ITfLangBarItemButton, ITfLangBarItemMgr, ITfRange, ITfSource, ITfTextEditSink,
    ITfTextEditSink_Impl, ITfTextInputProcessor, ITfTextInputProcessorEx,
    ITfTextInputProcessorEx_Impl, ITfTextInputProcessor_Impl, ITfTextLayoutSink,
    ITfTextLayoutSink_Impl, ITfThreadFocusSink, ITfThreadFocusSink_Impl, ITfThreadMgr,
    ITfThreadMgrEventSink, ITfThreadMgrEventSink_Impl, TfLayoutCode, GUID_PROP_ATTRIBUTE,
    TF_AE_NONE, TF_ANCHOR_END, TF_ANCHOR_START, TF_DEFAULT_SELECTION, TF_ES_ASYNC, TF_ES_READWRITE,
    TF_ES_SYNC, TF_IAS_QUERYONLY, TF_INVALID_COOKIE, TF_MOD_CONTROL, TF_PRESERVEDKEY, TF_SELECTION,
    TF_SELECTIONSTYLE, TF_TMAE_SECUREMODE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetCursorPos, GetForegroundWindow, GetGUIThreadInfo, GetMessageExtraInfo,
    GetMessageTime, PostMessageW, GA_ROOT, GUITHREADINFO, WM_INPUTLANGCHANGEREQUEST,
};
use windows_core::IUnknownImpl;

const PASS: Decision = Decision {
    eat: false,
    action: Action::Pass,
};

// ---------------------------------------------------------------------------------------------
// Process-wide resources

static ENGINE: OnceLock<Engine> = OnceLock::new();

fn engine() -> &'static Engine {
    ENGINE.get_or_init(|| {
        // Next to the DLL (dev install: <dir>\x64\t3a_tip.dll + <dir>\type3arabi.dat), then the
        // installed location.
        let mut candidates = Vec::new();
        if let Some(dir) = dll::dll_path().as_deref().and_then(|p| p.parent()) {
            candidates.push(dir.join(t3a_paths::DATA_FILE_NAME));
            if let Some(up) = dir.parent() {
                candidates.push(up.join(t3a_paths::DATA_FILE_NAME));
            }
        }
        candidates.push(t3a_paths::data_file_path());
        for path in &candidates {
            if !path.exists() {
                continue;
            }
            if let Ok(file) = t3a_data::DataFile::open(path) {
                let file: &'static t3a_data::DataFile = Box::leak(Box::new(file));
                if let Ok(view) = file.view() {
                    if let Ok(eng) = Engine::new(view) {
                        return eng;
                    }
                }
            }
        }
        t3a_paths::log_error("type3arabi.dat missing or invalid; using built-in seed tables");
        Engine::builtin()
    })
}

static USER_STORE: OnceLock<Option<Arc<UserStore>>> = OnceLock::new();

/// Opened on first use (first keystroke), not at activation (R4).
fn user_store() -> Option<Arc<UserStore>> {
    USER_STORE
        .get_or_init(|| {
            let dir = t3a_paths::user_store_dir();
            let read_only = t3a_paths::is_app_container();
            UserStore::open(&dir, read_only)
                .or_else(|_| UserStore::open(&dir, true))
                .ok()
                .map(Arc::new)
        })
        .clone()
}

fn with_scorer<R>(f: impl FnOnce(&dyn UserScorer) -> R) -> R {
    match user_store() {
        Some(store) => f(store.as_ref()),
        None => f(&NoUser),
    }
}

/// The user config and its modification time (docs/13). Missing or unreadable ⇒ defaults.
fn load_config() -> (Config, Option<std::time::SystemTime>) {
    let path = t3a_paths::config_path();
    let mtime = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    match std::fs::read_to_string(&path) {
        Ok(text) => (Config::parse(&text).0, mtime),
        Err(_) => (Config::default(), mtime),
    }
}

fn keymap(c: &Config) -> KeyMap {
    KeyMap::from_config(
        &c.key_commit_latin,
        &c.key_open_tashkeel,
        &c.key_commit_harakat,
    )
}

/// Reload config.toml if it changed on disk since it was read (docs/13). Returns whether the tray switch
/// changed. Call between words only: the engine settings change with it.
fn reload_config(s: &mut State) -> bool {
    let mtime = std::fs::metadata(t3a_paths::config_path())
        .and_then(|m| m.modified())
        .ok();
    if mtime == s.config_mtime {
        return false;
    }
    let (config, mtime) = load_config();
    let tray = config.tray_icon != s.config.tray_icon;
    s.keys = keymap(&config);
    s.session.set_settings(config.to_engine_settings());
    s.config = config;
    s.config_mtime = mtime;
    tray
}

/// Write `config` to config.toml as Settings does (temp file + rename) and return its new mtime.
/// Never called in AppContainer apps or on the secure desktop (`TrayOwner::tray_can_write`).
fn save_config(config: &Config) -> Option<std::time::SystemTime> {
    let path = t3a_paths::config_path();
    // Only the folder: `ensure_user_dir` also runs icacls (Settings and the installer do that once).
    std::fs::create_dir_all(path.parent()?).ok()?;
    let tmp = path.with_extension("toml.tip-tmp");
    std::fs::write(&tmp, config.to_toml()).ok()?;
    if std::fs::rename(&tmp, &path).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return None;
    }
    std::fs::metadata(&path).and_then(|m| m.modified()).ok()
}

/// The shared-mode compartment (docs/02 §10). `T3A_MODE_ISOLATE` (harnesses) derives a per-process one so a
/// test never switches the signed-in user's real mode.
fn mode_guid() -> GUID {
    static G: OnceLock<GUID> = OnceLock::new();
    *G.get_or_init(|| {
        let salt = if std::env::var_os("T3A_MODE_ISOLATE").is_some() {
            std::process::id() as u128
        } else {
            0
        };
        GUID::from_u128(GUID_COMPARTMENT_MODE ^ salt)
    })
}

/// The shared mode's value: `VT_I4` 1 = Arabic, 0 = Latin. An empty compartment (no app has switched yet)
/// is `None`, not Latin: `i32::try_from` would read `VT_EMPTY` as 0.
fn mode_value(v: &VARIANT) -> Option<i32> {
    // SAFETY: reading the discriminant of a VARIANT that TSF filled in.
    let vt = unsafe { v.Anonymous.Anonymous.vt };
    (vt == windows::Win32::System::Variant::VT_I4)
        .then(|| i32::try_from(v).ok())
        .flatten()
}

fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

// ---------------------------------------------------------------------------------------------
// State

/// What Backspace can undo right after a commit (docs/02 §12.2).
#[derive(Clone, Debug)]
struct ReEditAnchor {
    latin: String,
    word: String,
    trailing_space: bool,
    rank: usize,
}

pub struct State {
    thread_mgr: Option<ITfThreadMgr>,
    client_id: u32,
    secure_mode: bool,
    /// The popup's Settings button may start the Settings app: not on the secure desktop, not in
    /// AppContainer apps (docs/02 §14). Set at activation.
    settings_allowed: bool,
    cookie_thread_mgr: u32,
    cookie_thread_focus: u32,
    key_sink: bool,
    preserved_toggle: bool,
    attr_input: i32,
    attr_tashkeel: i32,
    session: Session<'static>,
    config: Config,
    config_mtime: Option<std::time::SystemTime>,
    keys: KeyMap,
    arabic_mode: bool,
    composition: Option<ITfComposition>,
    /// Context of the current composition: mouse clicks on the popup arrive outside any key event.
    context: Option<ITfContext>,
    selected: usize,
    page: usize,
    tashkeel: Option<TashkeelEditor>,
    anchor: Option<ReEditAnchor>,
    recent_words: Vec<String>,
    eaten: [bool; 256],
    popup: Option<PopupWindow>,
    text_rect: RECT,
    /// `text_rect` came from the app for the focused field (docs/02 §9): when a later query has no
    /// layout, the popup stays there instead of jumping to the caret or the pointer.
    rect_known: bool,
    /// Top-level window of the focused field (docs/02 §9): owns the popup.
    owner_hwnd: HWND,
    /// The context our composition lives in: keys arriving from another context first finalize it.
    comp_ctx: Option<ITfContext>,
    /// ITfTextEditSink advised on this context (docs/02 §8): a click that moves the caret out of the
    /// word being typed finalizes it, so typing goes on at the new caret.
    edit_sink: Option<(ITfContext, u32)>,
    /// ITfTextLayoutSink cookie on the same context (docs/02 §9): the popup follows the composition when
    /// the app moves or re-lays out the field (Start's search box settles after its panel animates in).
    layout_sink: u32,
    /// Input-scope class of the field the current word is typed in (docs/02 §7, R9), read when a word
    /// starts; with the context it was read for (raw pointer, identity only).
    scope: (usize, ScopeClass),
    /// Pending Shift press for the Shift-tap toggle (message time of the press).
    shift_down: Option<u32>,
    /// Keystroke (context, wParam, lParam, message time) whose scopes were read last.
    scope_stamp: (usize, usize, isize, i32),
    /// The input-indicator (tray) button while shown (langbar.rs, docs/02 §10).
    mode_button: Option<ITfLangBarItemButton>,
    /// `general.mode_scope = "global"` (default): the Arabic/Latin mode lives in a global compartment
    /// shared by every thread and process (docs/02 §10), with our change-sink cookie.
    mode_compartment: Option<(ITfCompartment, u32)>,
}

impl State {
    fn composing(&self) -> bool {
        !self.session.is_empty() || self.tashkeel.is_some()
    }

    fn page_size(&self) -> usize {
        self.config.candidates_per_page.clamp(5, 9) as usize
    }

    fn preview_text(&self) -> String {
        if let Some(ed) = &self.tashkeel {
            return ed.render();
        }
        let list = self.session.candidates();
        if self.config.inline_preview == "latin" {
            return list.raw.clone();
        }
        list.items
            .get(self.selected)
            .or_else(|| list.items.first())
            .map_or_else(|| list.raw.clone(), |c| c.text.clone())
    }

    fn preview_op(&self) -> DocOp {
        DocOp::Preview
    }

    fn popup_model(&self) -> PopupModel {
        if let Some(ed) = &self.tashkeel {
            return PopupModel::Tashkeel(TashkeelModel {
                picks: ed.picks.clone(),
                from_typing: ed.from_typing,
                highlighted_pick: ed.highlighted_pick,
                word: ed.render(),
                focused_letter: ed.focused_letter,
                selected: ed.selection(),
            });
        }
        let list = self.session.candidates();
        let ps = self.page_size();
        let total = list.items.len();
        let pages = total.div_ceil(ps).max(1);
        let page = self.page.min(pages - 1);
        let start = page * ps;
        let end = (start + ps).min(total);
        let rows = list.items[start..end]
            .iter()
            .map(|c| Row {
                text: c.text.clone(),
                marker: match c.kind {
                    CandidateKind::Completion => RowMarker::Completion,
                    CandidateKind::Custom => RowMarker::Custom,
                    CandidateKind::RawLatin => RowMarker::RawLatin,
                    _ => RowMarker::None,
                },
                rtl: c.kind != CandidateKind::RawLatin,
            })
            .collect();
        let footer = if pages > 1 {
            Footer::Paging {
                page: (page + 1).min(255) as u8,
                pages: pages.min(255) as u8,
            }
        } else if self.config.footer_hints == "never" {
            Footer::Hidden
        } else {
            Footer::Hints
        };
        let badge = self.config.show_dialect_badge.then(|| {
            t3a_engine::dialect::argmax(&self.session.dialect())
                .arabic_name()
                .to_string()
        });
        PopupModel::List(ListModel {
            latin: list.raw.clone(),
            badge,
            rows,
            highlighted: self.selected.saturating_sub(start),
            footer,
            settings: self.settings_allowed,
        })
    }
}

/// A document change, executed inside an edit session by `apply`.
enum DocOp {
    /// Show the *current* composing word (starts the composition if needed) and place the popup.
    /// The text is read from state when the session runs, never captured at request time: an edit
    /// session may run asynchronously after a later commit, and a captured preview would then
    /// reopen a composition with stale text (docs/02 §8).
    Preview,
    /// Replace the composition (if any) with `text`, end it, then insert `suffix` after it.
    Commit { text: Vec<u16>, suffix: Vec<u16> },
    /// End the composition keeping whatever it shows (focus change, deactivation).
    Finalize,
    /// Re-read the composition's screen rectangle and move the popup (layout change, docs/02 §9).
    Relayout,
    /// Insert text at the caret (no composition).
    Insert(Vec<u16>),
    /// If the text before the caret is `expect`, turn it back into a composition showing the
    /// restored preview; otherwise behave like a plain Backspace.
    ReEdit { expect: Vec<u16> },
}

// ---------------------------------------------------------------------------------------------
// COM object

#[implement(
    ITfTextInputProcessor,
    ITfTextInputProcessorEx,
    ITfThreadMgrEventSink,
    ITfThreadFocusSink,
    ITfKeyEventSink,
    ITfTextEditSink,
    ITfTextLayoutSink,
    ITfCompositionSink,
    ITfDisplayAttributeProvider,
    ITfFnConfigure,
    ITfCompartmentEventSink
)]
pub struct TextService {
    state: RefCell<State>,
    /// Edit sessions queued asynchronously and neither run nor discarded yet. While > 0, new sessions
    /// are queued too, so document edits apply in request order (docs/02 §8). Outside `state` (sessions
    /// update it from any callback) and decremented when a session runs *or* is discarded by TSF, so a
    /// lost session can never leave every later edit queued (the "frozen editor" of 2026-09-25).
    pending: Rc<Cell<u32>>,
    /// OnCompositionTerminated arrived while `state` was busy: the next key drops the dead composition.
    terminated: Cell<bool>,
    /// Safe passthrough (R2): popup hidden and composition ended once after a caught panic.
    cleaned_up: Cell<bool>,
    // Layout notifications (docs/02 §9). Re-reading the composition's position (GetTextExt) is itself
    // a layout change in IMM32 apps (CUAS): reported right after our edit session, before the app's
    // message loop runs again. Following every notification looped forever inside TSF's queue and
    // froze the app (Subtitle Edit 5, 2026-10-05, D65). The four fields below keep notifications
    // from feeding themselves.
    /// One of our edit sessions is running: notifications meanwhile are our own edit or query.
    in_edit: Rc<Cell<bool>>,
    /// A Relayout edit session is queued and has not run yet: further notifications wait for it.
    relayout_queued: Rc<Cell<bool>>,
    /// The last Relayout found the composition where it was. Until the app's message loop runs again
    /// (the popup's `Pumped` marker) a notification can only be the echo of that query: ignored. A
    /// real move arrives with the app's own messages, after the marker.
    layout_settled: Cell<bool>,
    /// Relayouts left for the word shown by the last Preview: a hard stop for a host whose
    /// notifications would keep "moving" the field forever.
    relayout_budget: Cell<u8>,
}

/// Relayouts allowed per shown word: plenty for a panel that settles in a few steps (Start's search
/// box animating in), a bound for anything else.
const RELAYOUT_BUDGET: u8 = 8;

/// One queued edit session in `TextService::pending`: counted while alive.
struct PendingToken(Rc<Cell<u32>>);

impl PendingToken {
    fn arm(counter: &Rc<Cell<u32>>) -> Self {
        counter.set(counter.get() + 1);
        PendingToken(counter.clone())
    }
}

impl Drop for PendingToken {
    fn drop(&mut self) {
        self.0.set(self.0.get().saturating_sub(1));
    }
}

/// Clears a flag when dropped (see `TextService::relayout_queued`).
struct ClearOnDrop(Rc<Cell<bool>>);

impl Drop for ClearOnDrop {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

/// Rate-limited diagnostics for recoveries on the edit path (never any text, R8).
fn diag(msg: &str) {
    use std::sync::atomic::{AtomicU32, Ordering};
    static COUNT: AtomicU32 = AtomicU32::new(0);
    if COUNT.fetch_add(1, Ordering::Relaxed) < 20 {
        t3a_paths::log_error(msg);
    }
}

/// Same COM object (identity through IUnknown).
fn same_object(a: &ITfContext, b: &ITfContext) -> bool {
    let (Ok(a), Ok(b)) = (
        a.cast::<windows::core::IUnknown>(),
        b.cast::<windows::core::IUnknown>(),
    ) else {
        return false;
    };
    a.as_raw() == b.as_raw()
}

impl TextService {
    pub fn new() -> windows::core::Result<Self> {
        let (config, config_mtime) = load_config();
        let keys = keymap(&config);
        let session = Session::new(engine(), config.to_engine_settings());
        add_object();
        Ok(Self {
            state: RefCell::new(State {
                thread_mgr: None,
                client_id: 0,
                secure_mode: false,
                scope: (0, ScopeClass::Normal),
                scope_stamp: (0, 0, 0, 0),
                shift_down: None,
                settings_allowed: false,
                cookie_thread_mgr: TF_INVALID_COOKIE,
                cookie_thread_focus: TF_INVALID_COOKIE,
                key_sink: false,
                preserved_toggle: false,
                attr_input: 0,
                attr_tashkeel: 0,
                session,
                config,
                config_mtime,
                keys,
                arabic_mode: true,
                composition: None,
                context: None,
                selected: 0,
                page: 0,
                tashkeel: None,
                anchor: None,
                recent_words: Vec::new(),
                eaten: [false; 256],
                popup: None,
                text_rect: RECT::default(),
                rect_known: false,
                owner_hwnd: HWND::default(),
                comp_ctx: None,
                edit_sink: None,
                layout_sink: TF_INVALID_COOKIE,
                mode_button: None,
                mode_compartment: None,
            }),
            pending: Rc::new(Cell::new(0)),
            terminated: Cell::new(false),
            cleaned_up: Cell::new(false),
            in_edit: Rc::new(Cell::new(false)),
            relayout_queued: Rc::new(Cell::new(false)),
            layout_settled: Cell::new(false),
            relayout_budget: Cell::new(0),
        })
    }
}

impl Drop for TextService {
    fn drop(&mut self) {
        release_object();
    }
}

fn toggle_key() -> TF_PRESERVEDKEY {
    TF_PRESERVEDKEY {
        uVKey: VK_SPACE.0 as u32,
        uModifiers: TF_MOD_CONTROL,
    }
}

impl ITfTextInputProcessor_Impl for TextService_Impl {
    fn Activate(
        &self,
        ptim: windows_core::Ref<'_, ITfThreadMgr>,
        tid: u32,
    ) -> windows::core::Result<()> {
        ITfTextInputProcessorEx_Impl::ActivateEx(self, ptim, tid, 0)
    }

    fn Deactivate(&self) -> windows::core::Result<()> {
        // Not `guard`: unadvising sinks and destroying the popup must also happen in passthrough.
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.finalize_composition();
            self.remove_tray_button();
            let shared = self
                .state
                .try_borrow_mut()
                .ok()
                .and_then(|mut s| s.mode_compartment.take());
            if let Some((comp, cookie)) = shared {
                // SAFETY: plain COM calls on the compartment we advised.
                unsafe {
                    if let Ok(src) = comp.cast::<ITfSource>() {
                        let _ = src.UnadviseSink(cookie);
                    }
                }
            }
            let (tm, tid, c_mgr, c_focus, key_sink, preserved, popup) = {
                let Ok(mut s) = self.state.try_borrow_mut() else {
                    return Ok(());
                };
                s.anchor = None;
                s.recent_words.clear();
                let layout = std::mem::replace(&mut s.layout_sink, TF_INVALID_COOKIE);
                if let Some((ctx, cookie)) = s.edit_sink.take() {
                    // SAFETY: plain COM calls on the context we advised.
                    unsafe {
                        if let Ok(src) = ctx.cast::<ITfSource>() {
                            let _ = src.UnadviseSink(cookie);
                            if layout != TF_INVALID_COOKIE {
                                let _ = src.UnadviseSink(layout);
                            }
                        }
                    }
                }
                let out = (
                    s.thread_mgr.take(),
                    s.client_id,
                    s.cookie_thread_mgr,
                    s.cookie_thread_focus,
                    s.key_sink,
                    s.preserved_toggle,
                    s.popup.take(),
                );
                s.cookie_thread_mgr = TF_INVALID_COOKIE;
                s.cookie_thread_focus = TF_INVALID_COOKIE;
                s.key_sink = false;
                s.preserved_toggle = false;
                out
            };
            drop(popup); // destroys the window on this (its owning) thread
            if let Some(tm) = tm {
                // SAFETY: plain COM calls on the thread manager we were activated with.
                unsafe {
                    if let Ok(source) = tm.cast::<ITfSource>() {
                        for cookie in [c_mgr, c_focus] {
                            if cookie != TF_INVALID_COOKIE {
                                let _ = source.UnadviseSink(cookie);
                            }
                        }
                    }
                    if let Ok(km) = tm.cast::<ITfKeystrokeMgr>() {
                        if preserved {
                            let guid = GUID::from_u128(GUID_PRESERVED_TOGGLE);
                            let _ = km.UnpreserveKey(&guid, &toggle_key());
                        }
                        if key_sink {
                            let _ = km.UnadviseKeyEventSink(tid);
                        }
                    }
                }
            }
            Ok(())
        }));
        r.unwrap_or(Ok(()))
    }
}

impl ITfTextInputProcessorEx_Impl for TextService_Impl {
    fn ActivateEx(
        &self,
        ptim: windows_core::Ref<'_, ITfThreadMgr>,
        tid: u32,
        dwflags: u32,
    ) -> windows::core::Result<()> {
        guard(Ok(()), || {
            let tm = ptim.ok()?.clone();
            let use_ctrl_space = {
                let Ok(mut s) = self.state.try_borrow_mut() else {
                    return Err(E_FAIL.into());
                };
                s.thread_mgr = Some(tm.clone());
                s.client_id = tid;
                s.secure_mode = (dwflags & TF_TMAE_SECUREMODE) != 0;
                s.settings_allowed = !s.secure_mode && !t3a_paths::is_app_container();
                s.arabic_mode = true;
                Toggle::parse(&s.config.mode_toggle) == Toggle::CtrlSpace
            };

            let mut cookies = (TF_INVALID_COOKIE, TF_INVALID_COOKIE);
            let mut key_sink = false;
            let mut preserved = false;
            let mut atoms = (0i32, 0i32);
            // SAFETY: plain COM calls; no state borrow is held.
            unsafe {
                if let Ok(source) = tm.cast::<ITfSource>() {
                    let unk: windows::core::IUnknown = self.to_interface();
                    if let Ok(c) = source.AdviseSink(&ITfThreadMgrEventSink::IID, &unk) {
                        cookies.0 = c;
                    }
                    if let Ok(c) = source.AdviseSink(&ITfThreadFocusSink::IID, &unk) {
                        cookies.1 = c;
                    }
                }
                if let Ok(km) = tm.cast::<ITfKeystrokeMgr>() {
                    let sink: ITfKeyEventSink = self.to_interface();
                    key_sink = km.AdviseKeyEventSink(tid, &sink, true).is_ok();
                    if use_ctrl_space {
                        let guid = GUID::from_u128(GUID_PRESERVED_TOGGLE);
                        let desc = utf16("Type3arabi Arabic/Latin");
                        preserved = km.PreserveKey(tid, &guid, &toggle_key(), &desc).is_ok();
                    }
                }
                if let Ok(cat) = CoCreateInstance::<_, ITfCategoryMgr>(
                    &CLSID_TF_CategoryMgr,
                    None,
                    CLSCTX_INPROC_SERVER,
                ) {
                    atoms.0 = cat.RegisterGUID(&GUID_ATTR_INPUT).unwrap_or(0) as i32;
                    atoms.1 = cat.RegisterGUID(&GUID_ATTR_TASHKEEL).unwrap_or(0) as i32;
                }
            }

            if let Ok(mut s) = self.state.try_borrow_mut() {
                s.cookie_thread_mgr = cookies.0;
                s.cookie_thread_focus = cookies.1;
                s.key_sink = key_sink;
                s.preserved_toggle = preserved;
                s.attr_input = atoms.0;
                s.attr_tashkeel = atoms.1;
            }
            self.join_shared_mode(&tm);
            self.sync_tray();
            Ok(())
        })
    }
}

impl ITfThreadMgrEventSink_Impl for TextService_Impl {
    fn OnInitDocumentMgr(
        &self,
        _: windows_core::Ref<'_, ITfDocumentMgr>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnUninitDocumentMgr(
        &self,
        _: windows_core::Ref<'_, ITfDocumentMgr>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnSetFocus(
        &self,
        _focus: windows_core::Ref<'_, ITfDocumentMgr>,
        _prev: windows_core::Ref<'_, ITfDocumentMgr>,
    ) -> windows::core::Result<()> {
        let r = guard(Ok(()), || {
            self.finalize_composition();
            if let Ok(mut s) = self.state.try_borrow_mut() {
                s.anchor = None;
                s.rect_known = false; // another field: its position is not known yet
                s.recent_words.clear();
                s.eaten = [false; 256]; // their key-ups go to the new focus
            }
            Ok(())
        });
        self.passthrough_cleanup();
        r
    }
    fn OnPushContext(&self, _: windows_core::Ref<'_, ITfContext>) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnPopContext(&self, _: windows_core::Ref<'_, ITfContext>) -> windows::core::Result<()> {
        Ok(())
    }
}

impl ITfThreadFocusSink_Impl for TextService_Impl {
    fn OnSetThreadFocus(&self) -> windows::core::Result<()> {
        let r = guard(Ok(()), || {
            // Back from Settings or another app's tray menu: pick up config changes (not the key path).
            let reloaded = self
                .state
                .try_borrow_mut()
                .is_ok_and(|mut s| s.session.is_empty() && reload_config(&mut s));
            if reloaded {
                self.sync_tray();
            }
            self.show_popup();
            Ok(())
        });
        self.passthrough_cleanup();
        r
    }
    fn OnKillThreadFocus(&self) -> windows::core::Result<()> {
        let r = guard(Ok(()), || {
            self.hide_popup();
            if let Ok(mut s) = self.state.try_borrow_mut() {
                s.eaten = [false; 256];
            }
            Ok(())
        });
        self.passthrough_cleanup();
        r
    }
}

impl ITfKeyEventSink_Impl for TextService_Impl {
    fn OnSetFocus(&self, _fforeground: BOOL) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnTestKeyDown(
        &self,
        pic: windows_core::Ref<'_, ITfContext>,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> windows::core::Result<BOOL> {
        let r = guard(Ok(BOOL::from(false)), || {
            self.track_shift_tap(wparam, true);
            let (decision, key) = self.decide(pic.as_ref(), wparam, lparam);
            if !decision.eat && key != Key::Modifier {
                self.drop_anchor();
            }
            Ok(BOOL::from(decision.eat))
        });
        self.passthrough_cleanup();
        r
    }

    fn OnKeyDown(
        &self,
        pic: windows_core::Ref<'_, ITfContext>,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> windows::core::Result<BOOL> {
        let r = guard(Ok(BOOL::from(false)), || {
            let (decision, key) = self.decide(pic.as_ref(), wparam, lparam);
            if decision.action != Action::ReEdit && key != Key::Modifier {
                self.drop_anchor();
            }
            let Some(ctx) = pic.as_ref() else {
                return Ok(BOOL::from(false));
            };
            if !decision.eat {
                // A key-up left over from an eaten press that lost its key-up must not eat this one's.
                if let Ok(mut s) = self.state.try_borrow_mut() {
                    s.eaten[wparam.0 & 0xFF] = false;
                }
                return Ok(BOOL::from(false));
            }
            if let Ok(mut s) = self.state.try_borrow_mut() {
                s.context = Some(ctx.clone());
            }
            let eaten = self.execute(ctx, decision.action);
            if eaten {
                if let Ok(mut s) = self.state.try_borrow_mut() {
                    s.eaten[wparam.0 & 0xFF] = true;
                }
            }
            Ok(BOOL::from(eaten))
        });
        self.passthrough_cleanup();
        r
    }

    fn OnTestKeyUp(
        &self,
        _pic: windows_core::Ref<'_, ITfContext>,
        wparam: WPARAM,
        _lparam: LPARAM,
    ) -> windows::core::Result<BOOL> {
        guard(Ok(BOOL::from(false)), || {
            if self.track_shift_tap(wparam, false) {
                // Shift tapped alone (mode_toggle = ShiftTap): like the Ctrl+Space toggle.
                let composing = self.state.try_borrow().is_ok_and(|s| s.composing());
                match (composing, _pic.as_ref()) {
                    (true, Some(ctx)) => {
                        self.execute(ctx, Action::CommitThenToggle);
                    }
                    _ => self.toggle_mode(),
                }
            }
            let eaten = self
                .state
                .try_borrow()
                .map(|s| s.eaten[wparam.0 & 0xFF])
                .unwrap_or(false);
            Ok(BOOL::from(eaten))
        })
    }

    fn OnKeyUp(
        &self,
        _pic: windows_core::Ref<'_, ITfContext>,
        wparam: WPARAM,
        _lparam: LPARAM,
    ) -> windows::core::Result<BOOL> {
        guard(Ok(BOOL::from(false)), || {
            let eaten = match self.state.try_borrow_mut() {
                Ok(mut s) => std::mem::replace(&mut s.eaten[wparam.0 & 0xFF], false),
                Err(_) => false,
            };
            Ok(BOOL::from(eaten))
        })
    }

    fn OnPreservedKey(
        &self,
        pic: windows_core::Ref<'_, ITfContext>,
        rguid: *const GUID,
    ) -> windows::core::Result<BOOL> {
        guard(Ok(BOOL::from(false)), || {
            // SAFETY: TSF passes a valid GUID pointer; checked for null.
            if rguid.is_null() || unsafe { *rguid } != GUID::from_u128(GUID_PRESERVED_TOGGLE) {
                return Ok(BOOL::from(false));
            }
            let composing = self
                .state
                .try_borrow()
                .map(|s| s.composing())
                .unwrap_or(false);
            match (composing, pic.as_ref()) {
                (true, Some(ctx)) => {
                    self.execute(ctx, Action::CommitThenToggle);
                }
                _ => self.toggle_mode(),
            }
            Ok(BOOL::from(true))
        })
    }
}

impl ITfTextEditSink_Impl for TextService_Impl {
    /// Any edit of the context ended (ours or the app's). If the selection moved out of our
    /// composition — the user clicked elsewhere in the field, or the app moved the caret — the word
    /// being typed is finalized as shown (no learning), and typing continues at the new caret instead
    /// of editing the word at its old place.
    fn OnEndEdit(
        &self,
        pic: windows_core::Ref<'_, ITfContext>,
        ecreadonly: u32,
        peditrecord: windows_core::Ref<'_, ITfEditRecord>,
    ) -> windows::core::Result<()> {
        let r = guard(Ok(()), || {
            let Some(ctx) = pic.as_ref() else {
                return Ok(());
            };
            let comp = match self.state.try_borrow() {
                Ok(s) if s.composing() => s.composition.clone(),
                _ => return Ok(()),
            };
            let Some(comp) = comp else {
                return Ok(());
            };
            // SAFETY: COM calls inside the read-only edit cookie TSF passed to this callback.
            let outside = unsafe {
                let changed = peditrecord
                    .as_ref()
                    .and_then(|r| r.GetSelectionStatus().ok())
                    .is_none_or(|b| b.as_bool());
                changed && selection_outside(ctx, ecreadonly, &comp)
            };
            if outside {
                self.finalize_composition();
            }
            Ok(())
        });
        self.passthrough_cleanup();
        r
    }
}

impl ITfTextLayoutSink_Impl for TextService_Impl {
    /// The app re-laid out or moved the field (docs/02 §9): while the list is shown, re-read the
    /// composition's screen rectangle and move the popup there. Start's search box reports a stale
    /// position for the first word while its panel animates in.
    ///
    /// Never from inside our own edit session, never the echo of our own re-read, at most one queued
    /// and within the word's budget: the re-read (GetTextExt) is itself a layout change in IMM32 apps,
    /// and an unconditional follow-up froze them (docs/02 §9, D65).
    fn OnLayoutChange(
        &self,
        pic: windows_core::Ref<'_, ITfContext>,
        _lcode: TfLayoutCode,
        _pview: windows_core::Ref<'_, ITfContextView>,
    ) -> windows::core::Result<()> {
        let r = guard(Ok(()), || {
            let Some(ctx) = pic.as_ref() else {
                return Ok(());
            };
            if self.in_edit.get()
                || self.relayout_queued.get()
                || self.layout_settled.get()
                || self.relayout_budget.get() == 0
            {
                return Ok(());
            }
            let ours = match self.state.try_borrow() {
                Ok(s) => {
                    s.composing()
                        && s.popup.as_ref().is_some_and(|p| p.is_visible())
                        && s.comp_ctx.as_ref().is_some_and(|c| same_object(c, ctx))
                }
                Err(_) => false,
            };
            if ours {
                self.relayout_budget.set(self.relayout_budget.get() - 1);
                self.relayout_queued.set(true);
                self.run(ctx, DocOp::Relayout);
            }
            Ok(())
        });
        self.passthrough_cleanup();
        r
    }
}

impl ITfCompositionSink_Impl for TextService_Impl {
    fn OnCompositionTerminated(
        &self,
        ecwrite: u32,
        pcomposition: windows_core::Ref<'_, ITfComposition>,
    ) -> windows::core::Result<()> {
        guard(Ok(()), || {
            // The host ended our composition (click elsewhere, app command…). The text it shows
            // stays; drop our side of it. No learning (docs/02 §8).
            let ctx_attr = pcomposition.as_ref().and_then(|c| {
                // SAFETY: COM calls on the composition being terminated, inside its edit cookie.
                unsafe {
                    let range = c.GetRange().ok()?;
                    let ctx = range.GetContext().ok()?;
                    Some((ctx, range))
                }
            });
            if let Some((ctx, range)) = ctx_attr {
                // SAFETY: ecwrite is the write cookie TSF granted for this callback.
                unsafe { clear_attr(&ctx, ecwrite, &range) };
            }
            match self.state.try_borrow_mut() {
                Ok(mut s) => {
                    s.composition = None;
                    s.comp_ctx = None;
                    s.session.reset();
                    s.tashkeel = None;
                    s.selected = 0;
                    s.page = 0;
                }
                // Busy (re-entered from our own edit): the next key applies it (`drop_dead_state`).
                Err(_) => self.terminated.set(true),
            }
            self.hide_popup();
            Ok(())
        })
    }
}

impl ITfDisplayAttributeProvider_Impl for TextService_Impl {
    fn EnumDisplayAttributeInfo(&self) -> windows::core::Result<IEnumTfDisplayAttributeInfo> {
        guard(
            Err(E_FAIL.into()),
            || Ok(EnumDisplayAttributeInfo::create()),
        )
    }

    fn GetDisplayAttributeInfo(
        &self,
        guid: *const GUID,
    ) -> windows::core::Result<ITfDisplayAttributeInfo> {
        guard(Err(E_FAIL.into()), || {
            if guid.is_null() {
                return Err(E_INVALIDARG.into());
            }
            // SAFETY: checked non-null.
            DisplayAttributeInfo::lookup(unsafe { &*guid }).ok_or_else(|| E_INVALIDARG.into())
        })
    }
}

// ---------------------------------------------------------------------------------------------
// Configuration entry point: Windows' keyboard options ("Options"/"Properties" of the keyboard in
// the language settings and the Text Services dialog) call ITfFnConfigure::Show (docs/05 §9).

impl ITfFunction_Impl for TextService_Impl {
    fn GetDisplayName(&self) -> windows::core::Result<windows::core::BSTR> {
        guard(Err(E_FAIL.into()), || {
            Ok(windows::core::BSTR::from("Type3arabi Settings"))
        })
    }
}

impl ITfFnConfigure_Impl for TextService_Impl {
    fn Show(
        &self,
        _hwndparent: HWND,
        _langid: u16,
        _rguidprofile: *const GUID,
    ) -> windows::core::Result<()> {
        guard(Err(E_FAIL.into()), || {
            // docs/02 §14: never start a process from a sandboxed app or the secure desktop.
            let secure = self
                .state
                .try_borrow()
                .map(|s| s.secure_mode)
                .unwrap_or(true);
            if secure || t3a_paths::is_app_container() {
                return Err(windows::Win32::Foundation::E_NOTIMPL.into());
            }
            if open_settings_app(None) {
                Ok(())
            } else {
                Err(E_FAIL.into())
            }
        })
    }
}

// ---------------------------------------------------------------------------------------------
// The shared Arabic/Latin mode (docs/02 §10)

impl ITfCompartmentEventSink_Impl for TextService_Impl {
    fn OnChange(&self, rguid: *const GUID) -> windows::core::Result<()> {
        guard(Ok(()), || {
            // SAFETY: TSF passes a valid GUID pointer for the call.
            if rguid.is_null() || unsafe { *rguid } != mode_guid() {
                return Ok(());
            }
            let (comp, local) = {
                let Ok(s) = self.state.try_borrow() else {
                    return Ok(());
                };
                let Some((c, _)) = s.mode_compartment.as_ref() else {
                    return Ok(());
                };
                (c.clone(), s.arabic_mode)
            };
            // SAFETY: plain COM call; no state borrow held.
            let value = unsafe { comp.GetValue() }.ok().and_then(|v| mode_value(&v));
            let Some(v) = value else {
                return Ok(());
            };
            let arabic = v != 0;
            if arabic != local {
                // Switched in another app or from the tray: a word being typed here is kept as shown.
                self.finalize_composition();
                if let Ok(mut s) = self.state.try_borrow_mut() {
                    s.arabic_mode = arabic;
                }
                self.refresh_tray();
            }
            Ok(())
        })
    }
}

// ---------------------------------------------------------------------------------------------
// The input-indicator button's view of the service (langbar.rs)

impl TrayOwner for TextService_Impl {
    fn tray_is_arabic(&self) -> bool {
        self.state
            .try_borrow()
            .map(|s| s.arabic_mode)
            .unwrap_or(true)
    }
    fn tray_set_arabic(&self, arabic: bool) {
        if self.tray_is_arabic() == arabic {
            return;
        }
        // A word being typed is kept as shown before switching (like the toggle key).
        self.finalize_composition();
        self.set_mode(arabic);
    }
    fn tray_windows_latin(&self) {
        // The word being typed is kept as shown, as for the toggle key.
        self.finalize_composition();
        let mut list = [HKL::default(); 64];
        // SAFETY: the slice is a valid writable buffer.
        let n = unsafe { GetKeyboardLayoutList(Some(&mut list)) } as usize;
        let loaded: Vec<usize> = list[..n.min(list.len())]
            .iter()
            .map(|h| h.0 as usize)
            .collect();
        // SAFETY: plain Win32 queries; GetFocus is this (the app's) thread's focus window.
        let target = unsafe {
            let focus = GetFocus();
            if focus.is_invalid() {
                GetForegroundWindow()
            } else {
                GetAncestor(focus, GA_ROOT)
            }
        };
        let Some(hkl) = crate::traymenu::latin_layout(&loaded).filter(|_| !target.is_invalid())
        else {
            // No Latin keyboard installed (or no window): Latin letters inside Type3arabi instead.
            self.set_mode(false);
            return;
        };
        // The same request Windows' own switcher and the global hotkey make (R6: no setting
        // changes); the Arabic/Latin mode stays Arabic for the way back.
        // SAFETY: posting a standard message to a top-level window.
        unsafe {
            let _ = PostMessageW(
                Some(target),
                WM_INPUTLANGCHANGEREQUEST,
                WPARAM(0),
                LPARAM(hkl as isize),
            );
        }
    }
    fn tray_config(&self) -> Option<(Config, Option<String>)> {
        let s = self.state.try_borrow().ok()?;
        let hint = crate::traymenu::toggle_hint(&s.config.mode_toggle);
        Some((s.config.clone(), hint))
    }
    fn tray_can_write(&self) -> bool {
        self.state.try_borrow().is_ok_and(|s| s.settings_allowed)
    }
    fn tray_command(&self, cmd: u32) {
        if !self.tray_can_write() {
            return;
        }
        // Mouse path, not the key path. Start from the newest file (Settings or another app may have
        // changed it), change one value, write it, apply it here now; other apps pick it up by mtime.
        self.finalize_composition();
        let (mut config, _) = load_config();
        if !crate::traymenu::apply(cmd, &mut config) {
            return;
        }
        let Some(mtime) = save_config(&config) else {
            t3a_paths::log_error("tray: could not save the settings");
            return;
        };
        if let Ok(mut s) = self.state.try_borrow_mut() {
            s.keys = keymap(&config);
            s.session.set_settings(config.to_engine_settings());
            s.config = config;
            s.config_mtime = Some(mtime);
        }
        self.sync_tray();
    }
    fn tray_open_settings(&self, page: Option<&str>) {
        if !open_settings_app(page) {
            t3a_paths::log_error("tray: could not start the Settings app");
        }
    }
    fn tray_secure(&self) -> bool {
        self.state
            .try_borrow()
            .map(|s| s.secure_mode)
            .unwrap_or(true)
    }
}

/// Start the Settings app installed next to this DLL (`<install>\x64\t3a_tip.dll` →
/// `<install>\Type3arabi Settings.exe`), on `page` if given (`--page shortcuts`). Runs in the
/// configuring process, never on the key path.
fn open_settings_app(page: Option<&str>) -> bool {
    let Some(dll) = dll::dll_path() else {
        return false;
    };
    let Some(exe) = dll
        .ancestors()
        .skip(1)
        .take(2)
        .map(|d| d.join("Type3arabi Settings.exe"))
        .find(|p| p.is_file())
    else {
        return false;
    };
    // CreateProcessW, not ShellExecuteW: this runs on the host app's UI thread, and the shell path
    // (COM, associations) took ~0.3 s there — a visible freeze of the app being typed in, longer when
    // the shell is busy. No handles are inherited from the host.
    use windows::Win32::System::Threading::{
        CreateProcessW, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, STARTUPINFOW,
    };
    let app: Vec<u16> = exe
        .as_os_str()
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let page = page.map(|p| format!(" --page {p}")).unwrap_or_default();
    let mut cmd: Vec<u16> = format!("\"{}\"{page}", exe.display())
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let dir: Vec<u16> = exe
        .parent()
        .map(|d| d.as_os_str().to_string_lossy().into_owned())
        .unwrap_or_default()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let si = STARTUPINFOW {
        cb: std::mem::size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut pi = PROCESS_INFORMATION::default();
    // SAFETY: NUL-terminated buffers that outlive the call; `cmd` is writable as CreateProcessW
    // requires; the returned handles are closed right away.
    unsafe {
        let ok = CreateProcessW(
            windows::core::PCWSTR(app.as_ptr()),
            Some(windows::core::PWSTR(cmd.as_mut_ptr())),
            None,
            None,
            false,
            PROCESS_CREATION_FLAGS(0),
            None,
            windows::core::PCWSTR(dir.as_ptr()),
            &si,
            &mut pi,
        )
        .is_ok();
        if ok {
            let _ = windows::Win32::Foundation::CloseHandle(pi.hThread);
            let _ = windows::Win32::Foundation::CloseHandle(pi.hProcess);
        }
        ok
    }
}

// ---------------------------------------------------------------------------------------------
// Key handling

impl TextService_Impl {
    /// Pure routing decision (docs/02 §5.1): identical for OnTestKeyDown and OnKeyDown.
    fn decide(&self, ctx: Option<&ITfContext>, wparam: WPARAM, lparam: LPARAM) -> (Decision, Key) {
        // SAFETY: GetMessageExtraInfo has no preconditions.
        if unsafe { GetMessageExtraInfo() }.0 as usize == crate::ids::REINJECT_MAGIC {
            return (PASS, Key::Other);
        }
        self.drop_dead_state(ctx);
        let Ok((arabic, composing, tid, url_latin)) = self.state.try_borrow().map(|s| {
            (
                s.arabic_mode,
                s.composing(),
                s.client_id,
                s.config.latin_in_url_email,
            )
        }) else {
            return (PASS, Key::Other);
        };
        let mut mode = evaluate_context_mode(ctx, arabic);
        let (key, mods) = translate_key(wparam, lparam);
        // Input scopes (R9): read when a word may start (a character key outside a composition), then
        // kept for the word. Passwords/PINs/numbers type Latin; IS_PRIVATE disables learning.
        if let Some(c) = ctx.filter(|_| mode != ContextMode::Off) {
            let id = c.as_raw() as usize;
            // Once per keystroke: OnTestKeyDown and OnKeyDown of the same key share the result.
            // SAFETY: GetMessageTime has no preconditions.
            let stamp = (id, wparam.0, lparam.0, unsafe { GetMessageTime() });
            let fresh = self
                .state
                .try_borrow()
                .is_ok_and(|s| s.scope_stamp != stamp);
            if fresh && !composing && matches!(key, Key::Char(_) | Key::NumpadDigit(_)) {
                let class = input_scopes(c, tid)
                    .map(|v| classify_scopes(&v, url_latin))
                    .unwrap_or(ScopeClass::Normal);
                if let Ok(mut s) = self.state.try_borrow_mut() {
                    s.scope = (id, class);
                    s.scope_stamp = stamp;
                }
            }
            let class = self
                .state
                .try_borrow()
                .map(|s| {
                    if s.scope.0 == id {
                        s.scope.1
                    } else {
                        ScopeClass::Normal
                    }
                })
                .unwrap_or(ScopeClass::Normal);
            if class == ScopeClass::Latin && mode == ContextMode::Arabic {
                mode = ContextMode::Latin;
            }
        }
        let Ok(s) = self.state.try_borrow() else {
            return (PASS, key);
        };
        let raw = s.session.candidates().raw.to_ascii_lowercase();
        let rs = RouterState {
            context: mode,
            composing: s.composing(),
            popup: if s.tashkeel.is_some() {
                Popup::Tashkeel
            } else if s.composing() {
                Popup::List
            } else {
                Popup::Hidden
            },
            reedit_anchor: s.anchor.is_some() && s.config.reedit_backspace,
            buffer_is_article: s.config.article_joining
                && matches!(raw.as_str(), "el" | "al" | "il" | "l"),
            toggle: Toggle::parse(&s.config.mode_toggle),
            keys: s.keys,
        };
        (classify(&rs, key, mods), key)
    }

    /// Before routing a key: forget a composition the host ended while we were busy, and end ours if
    /// the key comes from another context (the user clicked into another field of the same window,
    /// which does not always change the focused document manager). Either would otherwise leave the
    /// list or diacritics editor showing, eating keys whose edits can no longer land.
    fn drop_dead_state(&self, ctx: Option<&ITfContext>) {
        if self.terminated.take() {
            if let Ok(mut s) = self.state.try_borrow_mut() {
                s.composition = None;
                s.comp_ctx = None;
                s.session.reset();
                s.tashkeel = None;
                s.selected = 0;
                s.page = 0;
            }
            self.hide_popup();
            diag("composition ended by the app while busy; state reset");
        }
        let elsewhere = match (ctx, self.state.try_borrow()) {
            (Some(ctx), Ok(s)) => {
                s.composing() && s.comp_ctx.as_ref().is_some_and(|c| !same_object(c, ctx))
            }
            _ => false,
        };
        if elsewhere {
            self.finalize_composition();
            diag("key from another context; composition finalized");
        }
    }

    /// Safe passthrough (R2): after a caught panic, hide the popup and end the composition once, so
    /// no frozen list or editor stays on screen. Runs outside `guard` (which does nothing any more).
    fn passthrough_cleanup(&self) {
        if !is_disabled() || self.cleaned_up.replace(true) {
            return;
        }
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let popup = self
                .state
                .try_borrow_mut()
                .ok()
                .and_then(|mut s| s.popup.take());
            if let Some(mut p) = popup {
                p.hide();
            }
            self.finalize_composition();
        }));
    }

    /// Shift-tap toggle bookkeeping; true when a tap just completed and the toggle is Shift-tap.
    fn track_shift_tap(&self, wparam: WPARAM, down: bool) -> bool {
        const VK_SHIFT: usize = 0x10;
        const VK_LSHIFT: usize = 0xA0;
        const VK_RSHIFT: usize = 0xA1;
        let is_shift = matches!(wparam.0, VK_SHIFT | VK_LSHIFT | VK_RSHIFT);
        // SAFETY: GetMessageTime has no preconditions.
        let now = unsafe { GetMessageTime() } as u32;
        let Ok(mut s) = self.state.try_borrow_mut() else {
            return false;
        };
        let tapped = shift_tap(&mut s.shift_down, is_shift, down, now);
        tapped && Toggle::parse(&s.config.mode_toggle) == Toggle::ShiftTap
    }

    fn drop_anchor(&self) {
        if let Ok(mut s) = self.state.try_borrow_mut() {
            s.anchor = None;
        }
    }

    fn toggle_mode(&self) {
        let arabic = self
            .state
            .try_borrow()
            .map(|s| s.arabic_mode)
            .unwrap_or(true);
        self.set_mode(!arabic);
    }

    /// Set the Arabic/Latin mode here and, with the shared mode, for every app (docs/02 §10). The caller
    /// has already finalized a word being typed.
    fn set_mode(&self, arabic: bool) {
        let shared = {
            let Ok(mut s) = self.state.try_borrow_mut() else {
                return;
            };
            s.arabic_mode = arabic;
            s.mode_compartment
                .as_ref()
                .map(|c| (c.0.clone(), s.client_id))
        };
        if let Some((comp, tid)) = shared {
            // SAFETY: plain COM call, no state borrow held (our own OnChange may run inside it).
            let _ = unsafe { comp.SetValue(tid, &VARIANT::from(arabic as i32)) };
        }
        self.refresh_tray();
    }

    /// Adopt the shared mode and follow its changes (activation; `mode_scope = "per_app"` skips this).
    fn join_shared_mode(&self, tm: &ITfThreadMgr) {
        let per_app = self
            .state
            .try_borrow()
            .is_ok_and(|s| s.config.mode_scope == "per_app");
        if per_app {
            return;
        }
        // SAFETY: plain COM calls; no state borrow is held.
        unsafe {
            let Ok(comp) = tm
                .GetGlobalCompartment()
                .and_then(|m| m.GetCompartment(&mode_guid()))
            else {
                return;
            };
            let current = comp.GetValue().ok().and_then(|v| mode_value(&v));
            let Ok(src) = comp.cast::<ITfSource>() else {
                return;
            };
            let sink: ITfCompartmentEventSink = self.to_interface();
            let Ok(cookie) = src.AdviseSink(&ITfCompartmentEventSink::IID, &sink) else {
                return;
            };
            if let Ok(mut s) = self.state.try_borrow_mut() {
                if let Some(v) = current {
                    s.arabic_mode = v != 0; // a new app starts in the mode every other app is in
                }
                s.mode_compartment = Some((comp, cookie));
            } else {
                let _ = src.UnadviseSink(cookie);
            }
        }
    }

    /// Let the input indicator re-read the mode icon (no state borrow held: it calls GetIcon back).
    fn refresh_tray(&self) {
        let button = self
            .state
            .try_borrow()
            .ok()
            .and_then(|s| s.mode_button.clone());
        if let Some(b) = button {
            if let Ok(obj) = b.cast_object_ref::<ModeButton>() {
                obj.refresh();
            }
        }
    }

    /// Show or remove the tray button to match `appearance.tray_icon` (activation, config reloads).
    fn sync_tray(&self) {
        let (want, has, tm) = {
            let Ok(s) = self.state.try_borrow() else {
                return;
            };
            (
                s.config.tray_icon,
                s.mode_button.is_some(),
                s.thread_mgr.clone(),
            )
        };
        if want == has {
            return;
        }
        if !want {
            self.remove_tray_button();
            return;
        }
        let Some(tm) = tm else {
            return;
        };
        // Failure only means no tray icon.
        let Ok(mgr) = tm.cast::<ITfLangBarItemMgr>() else {
            return;
        };
        let b: ITfLangBarItemButton = ModeButton::new(self.to_interface()).into();
        let Some(item) = langbar::as_item(&b) else {
            return;
        };
        // SAFETY: plain COM call; no state borrow is held.
        if unsafe { mgr.AddItem(&item) }.is_ok() {
            if let Ok(mut s) = self.state.try_borrow_mut() {
                s.mode_button = Some(b);
                return;
            }
            // SAFETY: as above.
            let _ = unsafe { mgr.RemoveItem(&item) };
        }
        if let Ok(obj) = b.cast_object_ref::<ModeButton>() {
            obj.detach();
        }
    }

    fn remove_tray_button(&self) {
        let (button, tm) = {
            let Ok(mut s) = self.state.try_borrow_mut() else {
                return;
            };
            (s.mode_button.take(), s.thread_mgr.clone())
        };
        let Some(button) = button else {
            return;
        };
        if let Ok(b) = button.cast_object_ref::<ModeButton>() {
            b.detach(); // breaks the button -> service reference cycle
        }
        if let (Some(tm), Some(item)) = (tm, langbar::as_item(&button)) {
            if let Ok(mgr) = tm.cast::<ITfLangBarItemMgr>() {
                // SAFETY: plain COM call; no state borrow is held.
                let _ = unsafe { mgr.RemoveItem(&item) };
            }
        }
    }

    /// Execute an eaten key's action. Returns whether the key stays eaten (false = let the host
    /// also process it, used for commit-then-pass keys like Enter/arrows/Ctrl combos).
    fn execute(&self, ctx: &ITfContext, action: Action) -> bool {
        match action {
            Action::Pass => false,
            Action::AppendChar(c) => {
                self.push_char(ctx, InputChar::new(c));
                true
            }
            Action::AppendLiteralDigit(d) => {
                self.push_char(ctx, InputChar::numpad(d));
                true
            }
            Action::ArticleHyphen => true,
            Action::Backspace => {
                let op = {
                    let Ok(mut s) = self.state.try_borrow_mut() else {
                        return false;
                    };
                    with_scorer(|u| s.session.pop(u).is_some());
                    s.selected = 0;
                    s.page = 0;
                    if s.session.is_empty() {
                        None
                    } else {
                        Some(s.preview_op())
                    }
                };
                match op {
                    Some(op) => self.run(ctx, op),
                    None => {
                        self.hide_popup();
                        self.run(
                            ctx,
                            DocOp::Commit {
                                text: Vec::new(),
                                suffix: Vec::new(),
                            },
                        );
                    }
                }
                true
            }
            Action::ReEdit => self.reedit(ctx),
            Action::NextCandidate | Action::PrevCandidate | Action::NextPage | Action::PrevPage => {
                let op = {
                    let Ok(mut s) = self.state.try_borrow_mut() else {
                        return false;
                    };
                    let total = s.session.candidates().items.len();
                    if total == 0 {
                        return true;
                    }
                    let ps = s.page_size();
                    match action {
                        Action::NextCandidate => s.selected = (s.selected + 1) % total,
                        Action::PrevCandidate => s.selected = (s.selected + total - 1) % total,
                        Action::NextPage if (s.page + 1) * ps < total => {
                            s.selected = (s.page + 1) * ps
                        }
                        Action::PrevPage if s.page > 0 => s.selected = (s.page - 1) * ps,
                        _ => {}
                    }
                    s.page = s.selected / ps;
                    s.preview_op()
                };
                self.run(ctx, op);
                true
            }
            Action::CommitSpace => {
                self.commit(ctx, CommitHow::Space, None);
                true
            }
            Action::CommitNoSpace => {
                self.commit(ctx, CommitHow::Enter, None);
                true
            }
            Action::CommitWithHarakat => {
                self.commit(ctx, CommitHow::WithHarakat, None);
                true
            }
            Action::CommitRaw | Action::CommitRawSpace => {
                if let Ok(mut s) = self.state.try_borrow_mut() {
                    s.tashkeel = None;
                    let items = &s.session.candidates().items;
                    s.selected = items
                        .iter()
                        .position(|c| c.kind == CandidateKind::RawLatin)
                        .unwrap_or(items.len().saturating_sub(1));
                }
                let how = if action == Action::CommitRawSpace {
                    CommitHow::Space
                } else {
                    CommitHow::Enter
                };
                self.commit(ctx, how, None);
                true
            }
            Action::CommitThenPunctuation(c) => {
                self.commit(ctx, CommitHow::Punctuation, Some(c));
                true
            }
            Action::CommitThenType(c) => {
                self.commit(ctx, CommitHow::Enter, None);
                self.push_char(ctx, InputChar::new(c));
                true
            }
            Action::CommitAndReinject => {
                self.commit(ctx, CommitHow::Enter, None);
                false // the host now receives the key itself (docs/02 §5.3, pass-through variant)
            }
            Action::InsertLatin(c) => {
                self.run(ctx, DocOp::Insert(utf16(c.encode_utf8(&mut [0; 4]))));
                true
            }
            Action::InsertPunctuation(c) => {
                let p = self
                    .state
                    .try_borrow()
                    .map(|s| t3a_engine::display::punctuation(c, s.config.arabic_punctuation))
                    .unwrap_or(c);
                self.run(ctx, DocOp::Insert(utf16(p.encode_utf8(&mut [0; 4]))));
                true
            }
            Action::ToggleMode => {
                self.toggle_mode();
                true
            }
            Action::CommitThenToggle => {
                self.commit(ctx, CommitHow::Enter, None);
                self.toggle_mode();
                true
            }
            Action::OpenTashkeel => {
                let op = {
                    let Ok(mut s) = self.state.try_borrow_mut() else {
                        return false;
                    };
                    let idx = s.selected;
                    let Some(c) = s.session.candidates().items.get(idx) else {
                        return true;
                    };
                    if c.kind == CandidateKind::RawLatin {
                        return true;
                    }
                    let word = c.text.clone();
                    let vh = s.session.vowel_harakat(idx);
                    let picks = s.session.vocalizations(idx);
                    let from_typing = vh.is_some() && picks.first() == vh.as_ref();
                    s.tashkeel = Some(TashkeelEditor::new(&word, picks, from_typing));
                    s.preview_op()
                };
                self.run(ctx, op);
                true
            }
            Action::Tashkeel(cmd) => {
                let result = {
                    let Ok(mut s) = self.state.try_borrow_mut() else {
                        return false;
                    };
                    let Some(ed) = s.tashkeel.as_mut() else {
                        return true;
                    };
                    match ed.apply_cmd(cmd) {
                        TashkeelAction::Continue => Some(s.preview_op()),
                        TashkeelAction::BackToList => {
                            s.tashkeel = None;
                            Some(s.preview_op())
                        }
                        TashkeelAction::Commit(_) => None,
                    }
                };
                match result {
                    Some(op) => self.run(ctx, op),
                    None => self.commit(ctx, CommitHow::Enter, None),
                }
                true
            }
        }
    }

    /// Mouse input on the popup (docs/05 §3.4, §4.4): mapped onto the same actions as the keys.
    fn on_popup_event(&self, ev: PopupEvent) {
        if ev == PopupEvent::Pumped {
            // The app's message loop ran since the last Relayout: notifications are real again.
            self.layout_settled.set(false);
            return;
        }
        if ev == PopupEvent::Settings {
            // Mouse click, not the key path; the button is drawn only where starting a process is allowed.
            let allowed = self.state.try_borrow().is_ok_and(|s| s.settings_allowed);
            if allowed && !open_settings_app(None) {
                t3a_paths::log_error("popup: could not start the Settings app");
            }
            return;
        }
        let mut select = None;
        let (ctx, action) = {
            let Ok(s) = self.state.try_borrow() else {
                return;
            };
            let Some(ctx) = s.context.clone() else {
                return;
            };
            let action = match ev {
                PopupEvent::WheelUp => Some(Action::PrevCandidate),
                PopupEvent::WheelDown => Some(Action::NextCandidate),
                PopupEvent::Row(row) => {
                    // Row n of the visible page → candidate index; commit it like Space.
                    let idx = s.page * s.page_size() + row;
                    if idx < s.session.candidates().items.len() {
                        select = Some(idx);
                        Some(Action::CommitSpace)
                    } else {
                        None
                    }
                }
                PopupEvent::Letter {
                    index,
                    toggle,
                    range,
                } => {
                    let mode = if range {
                        SelectMode::Range
                    } else if toggle {
                        SelectMode::Toggle
                    } else {
                        SelectMode::Only
                    };
                    Some(Action::Tashkeel(TashkeelCmd::Select(
                        index.min(u8::MAX as usize) as u8,
                        mode,
                    )))
                }
                PopupEvent::Mark(i) => {
                    let cmd = [
                        TashkeelCmd::Fatha,
                        TashkeelCmd::Damma,
                        TashkeelCmd::Kasra,
                        TashkeelCmd::Sukun,
                        TashkeelCmd::ShaddaToggle,
                        TashkeelCmd::Fathatan,
                        TashkeelCmd::Dammatan,
                        TashkeelCmd::Kasratan,
                        TashkeelCmd::DaggerAlif,
                        TashkeelCmd::Clear,
                    ];
                    cmd.get(i).map(|&c| Action::Tashkeel(c))
                }
                PopupEvent::ClearAll => Some(Action::Tashkeel(TashkeelCmd::ClearAll)),
                PopupEvent::Pick(i) => Some(Action::Tashkeel(TashkeelCmd::QuickPick(
                    (i + 1).min(u8::MAX as usize) as u8,
                ))),
                PopupEvent::Settings | PopupEvent::Pumped => None,
            };
            (ctx, action)
        };
        if let (Some(idx), Ok(mut s)) = (select, self.state.try_borrow_mut()) {
            s.selected = idx;
        }
        if let Some(action) = action {
            self.execute(&ctx, action);
        }
    }

    fn push_char(&self, ctx: &ITfContext, ch: InputChar) {
        let mut tray_changed = false;
        let op = {
            let Ok(mut s) = self.state.try_borrow_mut() else {
                return;
            };
            if s.session.is_empty() {
                s.anchor = None;
                // Pick up Settings changes (shortcuts, style) at the start of each word.
                tray_changed = reload_config(&mut s);
                let prev = s.recent_words.clone();
                let refs: Vec<&str> = prev.iter().map(String::as_str).collect();
                s.session.set_context(&refs);
                if let Some(store) = user_store() {
                    store.sync(); // pick up other processes' learning once per word
                }
            }
            with_scorer(|u| {
                s.session.push(ch, u);
            });
            s.selected = 0;
            s.page = 0;
            if s.session.is_empty() {
                return; // character not accepted by the engine
            }
            s.preview_op()
        };
        if tray_changed {
            self.sync_tray(); // rare: only when Settings changed the tray switch
        }
        self.run(ctx, op);
    }

    /// Commit the highlighted candidate (or the tashkeel editor's word), then `suffix`.
    fn commit(&self, ctx: &ITfContext, how: CommitHow, punct: Option<char>) {
        let op = {
            let Ok(mut s) = self.state.try_borrow_mut() else {
                return;
            };
            if !s.composing() {
                return;
            }
            let idx = s.selected;
            let list = s.session.candidates();
            let latin = list.raw.clone();
            // Learning remembers candidates as listed, marks kept (docs/03 §9.1, bug 2026-12).
            let top = list.items.first().map(|c| c.text.clone());
            let picked_base = list.items.get(idx).map(|c| c.text.clone());
            let list_key = list.key.clone();
            let (text, key, base, trailing_space, learnable) = match s.tashkeel.take() {
                Some(ed) => {
                    let base = picked_base;
                    let key = list_key;
                    s.session.reset();
                    (
                        ed.render(),
                        key,
                        base.clone().unwrap_or_default(),
                        how == CommitHow::Space,
                        base.is_some(),
                    )
                }
                None => {
                    let c = s.session.commit(idx, how);
                    let space = c.trailing == Trailing::Space;
                    (c.text, c.key, c.shown, space, c.learnable)
                }
            };
            // R9: no learning on the secure desktop, in private (IS_PRIVATE) or Latin-only fields.
            let scope_learns = s.scope.1 == ScopeClass::Normal;
            if learnable
                && s.config.learning_enabled
                && !s.secure_mode
                && scope_learns
                && !key.is_empty()
            {
                if let Some(store) = user_store() {
                    if !store.is_read_only() {
                        store.record(&key, &base, idx, idx > 0, top.as_deref());
                    }
                }
            }

            let mut suffix = String::new();
            if trailing_space {
                suffix.push(' ');
            }
            if let Some(c) = punct {
                suffix.push(t3a_engine::display::punctuation(
                    c,
                    s.config.arabic_punctuation,
                ));
            }
            s.anchor = punct.is_none().then(|| ReEditAnchor {
                latin,
                word: text.clone(),
                trailing_space,
                rank: idx,
            });
            if text.chars().any(|c| ('\u{0621}'..='\u{064A}').contains(&c)) {
                s.recent_words.push(t3a_engine::arabic::strip_marks(&text));
                let excess = s.recent_words.len().saturating_sub(2);
                s.recent_words.drain(..excess);
            }
            s.selected = 0;
            s.page = 0;
            DocOp::Commit {
                text: utf16(&text),
                suffix: utf16(&suffix),
            }
        };
        self.hide_popup();
        self.run(ctx, op);
    }

    /// Backspace right after a commit (docs/02 §12.2).
    fn reedit(&self, ctx: &ITfContext) -> bool {
        let op = {
            let Ok(mut s) = self.state.try_borrow_mut() else {
                return false;
            };
            let Some(anchor) = s.anchor.take() else {
                return false;
            };
            if anchor.trailing_space {
                // Step 1: the host deletes the space itself; keep the anchor for the next Backspace.
                s.anchor = Some(ReEditAnchor {
                    trailing_space: false,
                    ..anchor
                });
                return false;
            }
            with_scorer(|u| {
                s.session.restore(&anchor.latin, u);
            });
            let total = s.session.candidates().items.len();
            s.selected = anchor.rank.min(total.saturating_sub(1));
            s.page = s.selected / s.page_size();
            s.tashkeel = None;
            DocOp::ReEdit {
                expect: utf16(&anchor.word),
            }
        };
        self.run(ctx, op);
        true
    }

    /// End the current composition keeping its text (focus change / deactivation). No learning.
    fn finalize_composition(&self) {
        let comp = match self.state.try_borrow_mut() {
            Ok(mut s) => {
                s.session.reset();
                s.tashkeel = None;
                s.selected = 0;
                s.page = 0;
                s.comp_ctx = None;
                s.composition.clone()
            }
            Err(_) => None,
        };
        self.hide_popup();
        let ctx = comp.and_then(|c| {
            // SAFETY: COM queries on our own live composition.
            unsafe { c.GetRange().and_then(|r| r.GetContext()).ok() }
        });
        if let Some(ctx) = ctx {
            self.run(&ctx, DocOp::Finalize);
        }
    }

    // -----------------------------------------------------------------------------------------
    // Popup

    fn hide_popup(&self) {
        let popup = self
            .state
            .try_borrow_mut()
            .ok()
            .and_then(|mut s| s.popup.take());
        if let Some(mut p) = popup {
            p.hide();
            if let Ok(mut s) = self.state.try_borrow_mut() {
                s.popup = Some(p);
            }
        }
    }

    fn show_popup(&self) {
        let (model, rect, popup, owner) = {
            let Ok(mut s) = self.state.try_borrow_mut() else {
                return;
            };
            if !s.composing() {
                return;
            }
            let model = s.popup_model();
            let owner = s.owner_hwnd;
            // A popup owned by another window (focus moved to another top-level window) or already
            // destroyed with its owner is replaced; dropping it destroys its window.
            let popup = s
                .popup
                .take()
                .filter(|p| p.owner() == owner && p.is_alive());
            (model, s.text_rect, popup, owner)
        };
        let Some(mut popup) = popup.or_else(|| {
            let mut p = PopupWindow::new_owned(owner).ok()?;
            let this = self.to_object();
            p.set_handler(std::rc::Rc::new(move |ev| {
                guard((), || this.on_popup_event(ev));
                this.passthrough_cleanup();
            }));
            Some(p)
        }) else {
            return;
        };
        popup.show(model, (rect.left, rect.top, rect.right, rect.bottom));
        if let Ok(mut s) = self.state.try_borrow_mut() {
            s.popup = Some(popup);
        }
    }

    // -----------------------------------------------------------------------------------------
    // Edit sessions

    fn run(&self, ctx: &ITfContext, op: DocOp) {
        let Ok(tid) = self.state.try_borrow().map(|s| s.client_id) else {
            return;
        };
        let this = self.to_object();
        let ctx2 = ctx.clone();
        // `ran`: the session has started (sync or async); `slot`: the pending-count token while it
        // is queued, dropped when it runs or when TSF discards it without running it.
        let ran = Rc::new(Cell::new(false));
        let slot: Rc<RefCell<Option<PendingToken>>> = Rc::new(RefCell::new(None));
        let (ran2, slot2) = (ran.clone(), slot.clone());
        // A Relayout's "queued" mark lives as long as the session: cleared when it ran, was refused,
        // or TSF released it unrun (the closure, and this guard with it, is dropped in every case).
        let queued =
            matches!(op, DocOp::Relayout).then(|| ClearOnDrop(self.relayout_queued.clone()));
        let in_edit = self.in_edit.clone();
        let session: ITfEditSession = EditSession::new(move |ec| {
            let _queued = queued;
            ran2.set(true);
            drop(slot2.borrow_mut().take());
            let outer = in_edit.replace(true);
            let r = apply(&this, &ctx2, ec, op);
            in_edit.set(outer);
            if let Err(e) = &r {
                diag(&format!("edit session failed: {:#010X}", e.code().0));
            }
            r
        })
        .into();
        // Order is everything: engine state already changed, and each edit must land in request
        // order (a late session applying after a later commit corrupts text — reproduced under load).
        // So: synchronous when nothing is queued; otherwise, or when TSF refuses a sync lock
        // (TF_E_SYNCHRONOUS, e.g. popup clicks), queue with TF_ES_ASYNC — never ASYNCDONTCARE,
        // which may run at once and overtake the sessions already queued. TSF runs its queue FIFO.
        // A session that ran and failed is never queued again (its work is done or impossible).
        // SAFETY: plain COM calls; no state borrow is held (the session may run synchronously).
        unsafe {
            if self.pending.get() == 0 {
                let _ = ctx.RequestEditSession(tid, &session, TF_ES_SYNC | TF_ES_READWRITE);
                if ran.get() {
                    return;
                }
            }
            *slot.borrow_mut() = Some(PendingToken::arm(&self.pending));
            let hr = ctx.RequestEditSession(tid, &session, TF_ES_ASYNC | TF_ES_READWRITE);
            if !matches!(hr, Ok(h) if h.is_ok()) && !ran.get() {
                drop(slot.borrow_mut().take()); // not queued
                diag("edit session refused by the app");
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Document operations (run inside an edit session with cookie `ec`)

fn apply(
    this: &TextService_Impl,
    ctx: &ITfContext,
    ec: u32,
    op: DocOp,
) -> windows::core::Result<()> {
    // SAFETY (whole fn): COM calls on live TSF objects inside a granted read/write edit session.
    unsafe {
        match op {
            DocOp::Preview => {
                let (comp, comp_ctx, atom, text, editor, known) = match this.state.try_borrow() {
                    // Nothing to show any more (committed or cancelled since the request).
                    Ok(s) if !s.composing() => return Ok(()),
                    Ok(s) => (
                        s.composition.clone(),
                        s.comp_ctx.clone(),
                        if s.tashkeel.is_some() {
                            s.attr_tashkeel
                        } else {
                            s.attr_input
                        },
                        utf16(&s.preview_text()),
                        s.tashkeel.is_some(),
                        s.rect_known,
                    ),
                    Err(_) => return Ok(()),
                };
                let mut restarted = comp.is_none();
                // Our composition, if it still takes text in this context. Apps can end or invalidate
                // it without telling us (a field re-rendered, text replaced): then start a new one
                // instead of failing every later key (the list/editor would stop responding).
                let mut range = None;
                if let Some(c) = &comp {
                    let here = comp_ctx.as_ref().is_none_or(|cc| same_object(cc, ctx));
                    if here {
                        range = c
                            .GetRange()
                            .ok()
                            .filter(|r| r.SetText(ec, 0, &text).is_ok());
                    }
                    if range.is_none() {
                        if here {
                            let _ = c.EndComposition(ec);
                        }
                        if let Ok(mut s) = this.state.try_borrow_mut() {
                            s.composition = None;
                            s.comp_ctx = None;
                        }
                        restarted = true;
                        diag("preview: composition lost; restarted");
                    }
                }
                if range.is_none() {
                    range = start_composition(this, ctx, ec)
                        .filter(|r| r.SetText(ec, 0, &text).is_ok());
                }
                match range {
                    Some(range) => {
                        set_attr(ctx, ec, &range, atom);
                        set_caret_end(ctx, ec, &range);
                        if anchor::requery_on_preview(editor, known, restarted) {
                            update_text_rect(this, ctx, ec, &range, false);
                        }
                    }
                    None => {
                        // Host refused a composition: still offer the candidate list at the caret.
                        if let Some(sel) = selection_range(ctx, ec) {
                            update_text_rect(this, ctx, ec, &sel, false);
                        }
                    }
                }
                // A new word on screen: the field may still move (Start's panel animating in).
                this.relayout_budget.set(RELAYOUT_BUDGET);
                this.layout_settled.set(false);
                this.show_popup();
            }
            DocOp::Relayout => {
                let (comp, before) = match this.state.try_borrow() {
                    Ok(s) if s.composing() => (s.composition.clone(), s.text_rect),
                    _ => return Ok(()),
                };
                if let Some(range) = comp.and_then(|c| c.GetRange().ok()) {
                    update_text_rect(this, ctx, ec, &range, true);
                    // Our own typing changes the layout too: only a real move repositions the popup.
                    // No move: settled until the app's message loop runs (echoes of this query come
                    // before that). Without a popup to carry the marker, the next Preview resets it.
                    let moved = this.state.try_borrow().is_ok_and(|s| s.text_rect != before);
                    if moved {
                        this.show_popup();
                    } else {
                        this.layout_settled.set(true);
                        if let Ok(s) = this.state.try_borrow() {
                            if let Some(p) = &s.popup {
                                p.post_marker();
                            }
                        }
                    }
                }
            }
            DocOp::Commit { text, suffix } => {
                let comp = this
                    .state
                    .try_borrow_mut()
                    .ok()
                    .and_then(|mut s| s.composition.take());
                let comp_ctx = this
                    .state
                    .try_borrow_mut()
                    .ok()
                    .and_then(|mut s| s.comp_ctx.take());
                let here = comp_ctx.as_ref().is_none_or(|cc| same_object(cc, ctx));
                let written = comp.as_ref().filter(|_| here).and_then(|comp| {
                    let range = comp.GetRange().ok()?;
                    range.SetText(ec, 0, &text).ok()?;
                    clear_attr(ctx, ec, &range);
                    set_caret_end(ctx, ec, &range);
                    Some(())
                });
                if let Some(comp) = &comp {
                    let _ = comp.EndComposition(ec);
                }
                match (comp, written) {
                    (Some(_), Some(())) => {
                        if !suffix.is_empty() {
                            insert_at_caret(ctx, ec, &suffix)?;
                        }
                    }
                    (Some(_), None) => {
                        // The composition was gone: insert the word at the caret instead.
                        diag("commit: composition lost; inserted at the caret");
                        let all: Vec<u16> = text.into_iter().chain(suffix).collect();
                        if !all.is_empty() {
                            insert_at_caret(ctx, ec, &all)?;
                        }
                    }
                    (None, _) => {
                        let all: Vec<u16> = text.into_iter().chain(suffix).collect();
                        if !all.is_empty() {
                            insert_at_caret(ctx, ec, &all)?;
                        }
                    }
                }
            }
            DocOp::Finalize => {
                let comp = this.state.try_borrow_mut().ok().and_then(|mut s| {
                    s.comp_ctx = None;
                    s.composition.take()
                });
                if let Some(comp) = comp {
                    if let Ok(range) = comp.GetRange() {
                        clear_attr(ctx, ec, &range);
                    }
                    let _ = comp.EndComposition(ec);
                }
            }
            DocOp::Insert(text) => insert_at_caret(ctx, ec, &text)?,
            DocOp::ReEdit { expect } => {
                let Some(sel) = selection_range(ctx, ec) else {
                    return Ok(());
                };
                let caret = sel.IsEmpty(ec).map(|b| b.as_bool()).unwrap_or(false);
                let mut restored = false;
                if caret && !expect.is_empty() {
                    let r = sel.Clone()?;
                    let mut moved = 0i32;
                    r.ShiftStart(ec, -(expect.len() as i32), &mut moved, std::ptr::null())?;
                    if moved.unsigned_abs() as usize == expect.len() {
                        let mut buf = vec![0u16; expect.len() + 1];
                        let mut got = 0u32;
                        r.GetText(ec, 0, &mut buf, &mut got)?;
                        if buf[..got as usize] == expect[..] {
                            r.SetText(ec, 0, &[])?;
                            restored = true;
                        }
                    }
                }
                if restored {
                    return apply(this, ctx, ec, DocOp::Preview);
                }
                // The text changed since the commit: undo the restore and act as plain Backspace.
                if let Ok(mut s) = this.state.try_borrow_mut() {
                    s.session.reset();
                    s.selected = 0;
                    s.page = 0;
                }
                this.hide_popup();
                if caret {
                    let r = sel.Clone()?;
                    let mut moved = 0i32;
                    r.ShiftStart(ec, -1, &mut moved, std::ptr::null())?;
                    r.SetText(ec, 0, &[])?;
                } else {
                    sel.SetText(ec, 0, &[])?;
                }
            }
        }
    }
    Ok(())
}

unsafe fn selection_range(ctx: &ITfContext, ec: u32) -> Option<ITfRange> {
    let ins: ITfInsertAtSelection = ctx.cast().ok()?;
    ins.InsertTextAtSelection(ec, TF_IAS_QUERYONLY, &[]).ok()
}

unsafe fn start_composition(
    this: &TextService_Impl,
    ctx: &ITfContext,
    ec: u32,
) -> Option<ITfRange> {
    let at = selection_range(ctx, ec)?;
    let cc: ITfContextComposition = ctx.cast().ok()?;
    let sink: ITfCompositionSink = this.to_interface();
    let comp = cc.StartComposition(ec, &at, &sink).ok()?;
    let range = comp.GetRange().ok()?;
    ensure_edit_sink(this, ctx);
    match this.state.try_borrow_mut() {
        Ok(mut s) => {
            s.composition = Some(comp);
            s.comp_ctx = Some(ctx.clone());
        }
        Err(_) => {
            let _ = comp.EndComposition(ec);
            return None;
        }
    }
    Some(range)
}

/// Watch edits of `ctx` (ITfTextEditSink): one context at a time, the one we compose in.
unsafe fn ensure_edit_sink(this: &TextService_Impl, ctx: &ITfContext) {
    let old = match this.state.try_borrow_mut() {
        Ok(mut s) => {
            if s.edit_sink
                .as_ref()
                .is_some_and(|(c, _)| same_object(c, ctx))
            {
                return;
            }
            (
                s.edit_sink.take(),
                std::mem::replace(&mut s.layout_sink, TF_INVALID_COOKIE),
            )
        }
        Err(_) => return,
    };
    if let (Some((c, cookie)), layout) = old {
        if let Ok(src) = c.cast::<ITfSource>() {
            let _ = src.UnadviseSink(cookie);
            if layout != TF_INVALID_COOKIE {
                let _ = src.UnadviseSink(layout);
            }
        }
    }
    let Ok(src) = ctx.cast::<ITfSource>() else {
        return;
    };
    let unk: windows::core::IUnknown = this.to_interface();
    if let Ok(cookie) = src.AdviseSink(&ITfTextEditSink::IID, &unk) {
        // Not every host supports layout notifications; the edit sink works without it.
        let layout = src
            .AdviseSink(&ITfTextLayoutSink::IID, &unk)
            .unwrap_or(TF_INVALID_COOKIE);
        match this.state.try_borrow_mut() {
            Ok(mut s) => {
                s.edit_sink = Some((ctx.clone(), cookie));
                s.layout_sink = layout;
            }
            Err(_) => {
                let _ = src.UnadviseSink(cookie);
                if layout != TF_INVALID_COOKIE {
                    let _ = src.UnadviseSink(layout);
                }
            }
        }
    }
}

/// Is the selection of `ctx` outside our composition's range (before its start or after its end)?
unsafe fn selection_outside(ctx: &ITfContext, ec: u32, comp: &ITfComposition) -> bool {
    let Ok(cr) = comp.GetRange() else {
        return false;
    };
    let mut sel = [TF_SELECTION::default()];
    let mut n = 0u32;
    if ctx
        .GetSelection(ec, TF_DEFAULT_SELECTION, &mut sel, &mut n)
        .is_err()
        || n == 0
    {
        return false;
    }
    let [sel] = sel;
    let Some(range) = ManuallyDrop::into_inner(sel.range) else {
        return false;
    };
    let before = range
        .CompareStart(ec, &cr, TF_ANCHOR_START)
        .is_ok_and(|c| c < 0);
    let after = range
        .CompareEnd(ec, &cr, TF_ANCHOR_END)
        .is_ok_and(|c| c > 0);
    before || after
}

unsafe fn insert_at_caret(ctx: &ITfContext, ec: u32, text: &[u16]) -> windows::core::Result<()> {
    let ins: ITfInsertAtSelection = ctx.cast()?;
    let range = ins.InsertTextAtSelection(ec, Default::default(), text)?;
    set_caret_end(ctx, ec, &range);
    Ok(())
}

unsafe fn set_caret_end(ctx: &ITfContext, ec: u32, range: &ITfRange) {
    let Ok(r) = range.Clone() else {
        return;
    };
    if r.Collapse(ec, TF_ANCHOR_END).is_err() {
        return;
    }
    let sel = [TF_SELECTION {
        range: ManuallyDrop::new(Some(r)),
        style: TF_SELECTIONSTYLE {
            ase: TF_AE_NONE,
            fInterimChar: false.into(),
        },
    }];
    let _ = ctx.SetSelection(ec, &sel);
    let [s] = sel;
    drop(ManuallyDrop::into_inner(s.range)); // release our reference
}

unsafe fn set_attr(ctx: &ITfContext, ec: u32, range: &ITfRange, atom: i32) {
    if atom == 0 {
        return;
    }
    if let Ok(prop) = ctx.GetProperty(&GUID_PROP_ATTRIBUTE) {
        let v = VARIANT::from(atom);
        let _ = prop.SetValue(ec, range, &v);
    }
}

unsafe fn clear_attr(ctx: &ITfContext, ec: u32, range: &ITfRange) {
    if let Ok(prop) = ctx.GetProperty(&GUID_PROP_ATTRIBUTE) {
        let _ = prop.Clear(ec, range);
    }
}

/// Screen rectangle of `range` for popup placement, with caret / cursor fallbacks (docs/02 §15).
/// `follow`: a re-query after a layout change (`Relayout`), which only ever moves the popup to where
/// the app says the word is — never to the caret or pointer fallback.
unsafe fn update_text_rect(
    this: &TextService_Impl,
    ctx: &ITfContext,
    ec: u32,
    range: &ITfRange,
    follow: bool,
) {
    let mut owner = HWND::default();
    let mut app = None;
    if let Ok(view) = ctx.GetActiveView() {
        owner = view.GetWnd().unwrap_or_default();
        let mut rc = RECT::default();
        let mut clipped = BOOL::from(false);
        if view.GetTextExt(ec, range, &mut rc, &mut clipped).is_ok() {
            let r = (rc.left, rc.top, rc.right, rc.bottom);
            // A rectangle on no monitor is no place on screen (a hidden input element, stale bounds).
            let on_screen = [(rc.left, rc.top), (rc.right, rc.bottom)]
                .iter()
                .any(|&(x, y)| {
                    !MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONULL).is_invalid()
                });
            if anchor::plausible(r) && on_screen {
                app = Some(r);
            }
        }
    }
    let known = match this.state.try_borrow() {
        Ok(s) if s.rect_known => Some(s.text_rect),
        _ => None,
    };
    let known = known.map(|k| (k.left, k.top, k.right, k.bottom));
    let rc;
    let choice = anchor::choose(app, known);
    if follow && choice == anchor::Anchor::Fallback {
        return;
    }
    if let anchor::Anchor::App((left, top, right, bottom))
    | anchor::Anchor::Keep((left, top, right, bottom)) = choice
    {
        rc = RECT {
            left,
            top,
            right,
            bottom,
        };
    } else {
        let mut gti = GUITHREADINFO {
            cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        if GetGUIThreadInfo(0, &mut gti).is_ok() && !gti.hwndCaret.is_invalid() {
            let mut tl = POINT {
                x: gti.rcCaret.left,
                y: gti.rcCaret.top,
            };
            let mut br = POINT {
                x: gti.rcCaret.right,
                y: gti.rcCaret.bottom,
            };
            let _ = ClientToScreen(gti.hwndCaret, &mut tl);
            let _ = ClientToScreen(gti.hwndCaret, &mut br);
            rc = RECT {
                left: tl.x,
                top: tl.y,
                right: br.x,
                bottom: br.y,
            };
        } else {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            rc = RECT {
                left: pt.x,
                top: pt.y,
                right: pt.x + 1,
                bottom: pt.y + 20,
            };
        }
    }
    // docs/02 §9: the view's window, else the focus window; the popup's owner is its top-level window.
    if owner.is_invalid() {
        owner = GetFocus();
    }
    if !owner.is_invalid() {
        owner = GetAncestor(owner, GA_ROOT);
    }
    if let Ok(mut s) = this.state.try_borrow_mut() {
        s.text_rect = rc;
        s.rect_known |= app.is_some();
        s.owner_hwnd = owner;
    }
}
