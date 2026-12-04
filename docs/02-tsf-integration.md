# 02 — TSF integration (the Windows side), precisely

Audience: the agent implementing `t3a-tip`, `t3a-ui` hosting, `t3a-hotkey`, and the installer's
registration step. Everything here is decided; spikes (S1–S5) confirm details and record results in
`docs/spikes/`.

Primary references (read the code, don't copy blindly):
- Microsoft **SampleIME** (C++, MIT): `microsoft/Windows-classic-samples/Samples/IME/cpp/SampleIME` — canonical structure.
- **saschanaz/ime-rs** — incremental Rust port of SampleIME, in working state.
- **mkpoli/ainuKey** — minimal working Rust (`windows-rs`) TIP with preedit + commit.
- **nathancorvussolis/corvusskk** and **rime/weasel** — mature C++ TIPs; mine them for app quirks.
- Docs: "Custom IME requirements" (learn.microsoft.com/windows/apps/develop/input/input-method-editor-requirements),
  TSF reference (msctf.h), "64-bit considerations for text services", "UILess mode overview".
Code may be adapted only from MIT/Apache/BSD sources, with attribution in `NOTICE.md`.

---

## 1. Identity (do not change once shipped — changing them orphans user installs)

| Item | Value |
|---|---|
| TIP CLSID | `{8A4B9277-1E2E-45E0-92A2-83FED833D8BF}` |
| Profile GUID | `{90D49398-54D3-4F08-9C15-0B38D0820A87}` |
| Display attribute: composing (preview) | `{3F94CF8A-3689-49C9-9597-18F7435E0FE8}` |
| Display attribute: tashkeel editing | `{5AD3E153-E0D0-41BA-8D1E-E8B312230016}` |
| Private compartment: engine mode (Arabic/Latin) | `{62E8BEAD-7142-47C3-9555-656FC8A9E8FA}` |
| Preserved key: mode toggle | `{35746905-7855-46BE-A409-AF7CC35C8FF7}` |
| MSI UpgradeCode | `{C71F4AAE-43FF-47DA-B6F0-582B0611BAF6}` |
| Spare (reserve for reconversion function provider) | `{51D93195-3C9E-4C04-BDE1-419D15F1015C}` |
| Profile description | `Type3arabi` (Windows shows **Arabic (Saudi Arabia) · Type3arabi**; tray abbreviation **ARA**) |
| COM ThreadingModel | `Apartment` |

All GUIDs live in `crates/t3a-tip/src/ids.rs` as `windows_core::GUID::from_u128(0x…)`.

## 2. Registration (`DllRegisterServer` / `DllUnregisterServer`)

Order (mirror in unregister, reversed):
1. **COM**: `HKLM\Software\Classes\CLSID\{CLSID}` default = `Type3arabi`,
   `\InprocServer32` default = full DLL path, `ThreadingModel = Apartment`. (Standard COM keys are
   allowed — R6.) On 64-bit Windows the x86 DLL registers into the WOW64 view automatically when
   `regsvr32` (32-bit) or the MSI 32-bit component runs it. ARM64 DLL registers in the native view.
   All three use the **same CLSID** so Windows presents one logical input method.
2. **Profiles**: `CoCreateInstance(CLSID_TF_InputProcessorProfiles)` → `ITfInputProcessorProfileMgr::RegisterProfile(
   CLSID, langid, PROFILE_GUID, "Type3arabi", iconFile = <this DLL path>, uIconIndex = -IDI_BRAND (resource id, negative),
   hklSubstitute = 0 (see §6.3), dwPreferredLayout = 0, bEnabledByDefault = TRUE, dwFlags = 0)` for the **one** LANGID in §2.1.
   `DllUnregisterServer` removes the profile from every Arabic LANGID (cleans installs of older dev builds).
3. **Categories** (`ITfCategoryMgr::RegisterCategory(CLSID, cat, CLSID)`) — only capabilities that are
   implemented: `GUID_TFCAT_TIP_KEYBOARD`, `GUID_TFCAT_DISPLAYATTRIBUTEPROVIDER`,
   `GUID_TFCAT_TIPCAP_IMMERSIVESUPPORT`, `GUID_TFCAT_TIPCAP_SYSTRAYSUPPORT`.
   Add `UIELEMENTENABLED` with the UIElement work (§9), `INPUTMODECOMPARTMENT` with the mode compartment
   (§10), `SECUREMODE` after a secure-desktop test. Claiming a capability we do not implement makes hosts
   call interfaces we do not provide.
4. The **installer** (not the DLL) then enables the keyboard for the user by adding the input-method tip
   `0401:{CLSID}{PROFILE}` to the ar-SA entry of the user language list (`Set-WinUserLanguageList`, or
   `InstallLayoutOrTip(tip, 0)`; note `ILOT_UNINSTALL = 0x1`, `ILOT_DEFPROFILE = 0x2`).
   Windows adds the language's default keyboard (Arabic 101) whenever a TIP is enabled for a language
   the user did not have, which costs an extra Win+Space stop. `t3a-hotkey --enable-profile` therefore
   removes, with `InstallLayoutOrTip(layout, ILOT_UNINSTALL)`, every ar-SA layout that was not enabled
   before, and unloads it from the running session (`UnloadKeyboardLayout`; otherwise it stays listed
   until sign-out). Layouts the user already had (in their *saved* list, not merely loaded) are kept.
   `t3a-hotkey --list-profiles` prints what the Win+Space flyout enumerates.
   **At every sign-in** Arabic 101 can come back without being in the saved list: the session *loads* the
   raw `00000401` layout (Owner report 2026-09-25, after reinstall + restart: saved list = Type3arabi only,
   yet `04010401` loaded and listed; again 2026-09-26 after several restarts, later than the old 3-minute
   schedule). Suspected source: the sign-in screen's own keyboards (`HKU\.DEFAULT` = system accounts; on the
   Owner's PC en-US + Arabic (Jordan) with Arabic (101), set by Windows, not by us) — unproven, the tidy log
   below is the evidence. The companion (`t3a-hotkey`, started by the Run key) therefore checks at start,
   20 s, 1 min and 3 min after sign-in (always), then every 5 minutes while `privacy.remove_stray_keyboards`
   is on (default; Settings › Learning & privacy, Owner 2026-09-26: not time critical). Each check makes one
   `GetKeyboardLayoutList` call and runs `tidy` only when the loaded layouts changed; a failed unload is
   retried at the next check. `tidy`: if Type3arabi is in the user's ar-SA list,
   every loaded *Arabic* layout (KLID `…0401`) that is not in that list is unloaded (`UnloadKeyboardLayout`).
   It writes nothing, never touches the hidden US base layout (`0401:00000409`) the TIP runs on, and keeps
   any Arabic layout the user added themselves. Each unload writes one line to the error log with the
   layouts loaded at that moment (layout ids only, R8). Manual run: `t3a-hotkey --tidy`.
   Never write `HKCU\Keyboard Layout\Preload` or similar directly (the dev uninstall script is the one
   exception: it repairs Preload entries an early broken build left behind).

### 2.1 LANGID registered (Owner decision O10, 2026-09-23)
Exactly **one**: `0x0401` (ar-SA). Users must see a single entry, "Arabic · Type3arabi", in the input
switcher. Dialects (LEV, EGY, GLF, IRQ, MAG, MSA) are an engine concern learned from what the user types
(`docs/03 §7`), never a user-visible keyboard choice, and the LANGID does **not** seed the dialect prior.
Windows has no country-neutral Arabic user language, so the language name shown is "Arabic (Saudi Arabia)".
(Superseded: registering under all 16 Arabic LANGIDs flooded the switcher with 16 entries.)

### 2.2 Resources in the DLL (via `embed-resource` build-dep + `t3a-tip/res/t3a.rc`)
- `IDI_BRAND` (id 101): black glyph **t3** (Manrope, OFL) in a white rounded box with 1-px 50%-black stroke; sizes
  16/20/24/32/40/48, 32-bit ARGB (`crates/t3a-tip/res/make_icons.py`). Microsoft's IME requirements: "All IME icons
  must be designed with black and white colors only", stored in the DLL, not loose .ico files. The Settings app,
  companion and installer keep the color logo. (No mode icons: there is no tray button, §10.)
- `VS_VERSIONINFO` with product/file version = workspace version, CompanyName = Owner's legal name.

## 3. COM object model

```
ClassFactory ──creates──► TextService   (one per thread that activates the TIP)
TextService implements:
  ITfTextInputProcessorEx         Activate/ActivateEx/Deactivate
  ITfThreadMgrEventSink           OnSetFocus (document focus changes)
  ITfThreadFocusSink              OnSetThreadFocus / OnKillThreadFocus (hide/show popup)
  ITfTextEditSink                 OnEndEdit (selection moved by user/app → finalize composition, drop re-edit anchor)
  ITfTextLayoutSink               OnLayoutChange (reposition popup; handles TF_E_NOLAYOUT apps)
  ITfKeyEventSink                 OnTestKeyDown/OnKeyDown/OnTestKeyUp/OnKeyUp/OnPreservedKey
  ITfCompositionSink              OnCompositionTerminated
  ITfDisplayAttributeProvider     EnumDisplayAttributeInfo / GetDisplayAttributeInfo
  ITfCompartmentEventSink         open/close + private mode compartment changes
  ITfFunctionProvider             exposes ITfFnConfigure (Settings) and later ITfFnReconversion (M9)
  ITfFnConfigure                  Show() → launch Settings app (desktop processes only)
Other objects:
  ModeButton (win/langbar.rs) : ITfLangBarItemButton, ITfSource   (GUID_LBI_INPUTMODE; tray mode icon ع/A, §10)
  CandidateUIElement   : ITfCandidateListUIElementBehavior (+ ITfCandidateListUIElement, ITfUIElement)
  EditSession          : ITfEditSession (closure-based: one struct holding a boxed FnOnce(ec) )
  DisplayAttributeInfo : ITfDisplayAttributeInfo (×2)
  EnumDisplayAttributeInfo : IEnumTfDisplayAttributeInfo
```

Implement with `windows::core::implement` (`#[implement(ITfTextInputProcessorEx, ITfKeyEventSink, …)]`).
State inside `TextService` is `RefCell`-based (single-threaded apartment) — never hold a `borrow_mut`
across a call that can re-enter TSF (RequestEditSession, SetText, EndComposition, UIElement calls).
Pattern: take the data you need, drop the borrow, call TSF, re-borrow.

Exports: `DllGetClassObject`, `DllCanUnloadNow` (object + lock counts), `DllRegisterServer`,
`DllUnregisterServer`. `DllMain` does nothing except store the module handle (no loader-lock work).

Every exported function and COM method body: `guard(|| { … })` (R1). `guard` returns the method's
failure value (usually `E_FAIL`; for `OnTestKeyDown` it returns `S_OK` with `*pfEaten = FALSE`).

## 4. Activation lifecycle

`ActivateEx(ptim, tid, flags)`:
1. Store `ITfThreadMgr`, client id `tid`, flags. Record `secure_mode = flags & TF_TMAE_SECUREMODE`,
   `uiless_only = flags & TF_TMAE_UIELEMENTENABLEDONLY`.
2. `ITfThreadMgrEx::GetActiveFlags` → `immersive = flags & TF_TMF_IMMERSIVEMODE`.
3. `app_container = token_is_appcontainer()` (`GetTokenInformation(TokenIsAppContainer)`).
4. `DATA.get_or_init(load_data)` — mmap `%ProgramFiles%\Type3arabi\type3arabi.dat`, validate header
   (magic, version, section table bounds). Failure ⇒ `disabled = true` (safe passthrough) + error log.
5. Load config snapshot (§6 of `docs/01`). Excluded process (config `apps.excluded`, match exe file
   name case-insensitively) ⇒ `disabled = true`.
6. Advise sinks: `ITfThreadMgrEventSink`, `ITfThreadFocusSink` (via `ITfSource` on thread mgr),
   `ITfKeystrokeMgr::AdviseKeyEventSink(tid, self, fForeground = TRUE)`, preserved key(s) (§10),
   compartment sinks (open/close global compartment + private mode compartment), text-edit + layout sinks
   on the currently focused context (re-advised in `OnSetFocus`).
7. Create the lang-bar input-mode item and add it (`ITfLangBarItemMgr::AddItem`).
8. Set `GUID_COMPARTMENT_KEYBOARD_OPENCLOSE` = open (Microsoft: "set the default IME mode to on").
9. Post (not call) a warm-up message to the popup's message-only window: creates D2D/DWrite factories
   off the critical path. Must return in ≤ 30 ms total (budget in `docs/06`).

`Deactivate()`: finalize any composition (commit the current inline preview as-is, no learning),
hide/destroy popup, unadvise everything in reverse order, release interfaces, flush user journal
channel (non-blocking send of a Flush message). Never block.

`OnSetFocus(new, prev)`: if composing in `prev` → finalize (as above). Hide popup. Re-advise
edit/layout sinks on `new`'s top context. Clear re-edit anchor.

## 5. Key routing

### 5.1 Principles
1. `OnTestKeyDown` must be **pure** (no state change, no edit sessions): it calls
   `KeyRouter::classify(&state, key) -> Decision { eat: bool, action: KeyAction }` and returns `eat`.
   `OnKeyDown` calls the same function and then executes `action`. (Identical inputs ⇒ identical decision.)
2. We **eat every printable key** while the TIP is enabled and a writable context has focus — in both
   Arabic and Latin modes — because the underlying HKL may be the Arabic 101 layout (see §6.3).
3. Keys with Ctrl or Alt (without being AltGr producing a character) or Win are never eaten, except
   our preserved keys and the in-composition keys listed below. If composing, they first trigger
   **commit-and-reinject** (§5.3).
4. Track keys eaten on key-down in a 256-bit set; eat the matching key-up; pass all other key-ups.
5. Any injected key carrying `dwExtraInfo == T3A_REINJECT_MAGIC (0x54334152, "T3AR")` is passed untouched.
   Read it with `GetMessageExtraInfo()` inside the sink.

### 5.2 Key table (Arabic mode). "Popup" = candidate list visible; "Tashkeel" = tashkeel editor open.

| Key | Idle (not composing) | Composing (Popup) | Tashkeel editor |
|---|---|---|---|
| Latin letter, top-row digit, `'` | Eat → start composition, append | Eat → append | Eat → mark command (`docs/05 §4.3`) |
| Numpad digit | Eat → start a number token (literal digit) | Eat → append as *literal digit* | Eat → ignore |
| `-` directly after `el/al/il/l` article | — | Eat → article joiner (no-op char, `docs/03 §6.4`) | — |
| Backspace | Re-edit check (§12.2); else Pass | Eat → remove last Latin char; empty ⇒ cancel composition | Eat → clear marks on focused letter; if none ⇒ back to list |
| Space | Pass | Eat → commit highlighted + space (unless article-join) | Eat → commit vocalized + space |
| Enter | Pass | Eat → commit highlighted, **no** newline | Eat → commit vocalized, no newline |
| Ctrl+Enter | Pass | Eat → commit highlighted with vowel-derived harakat | Eat → commit vocalized |
| Tab | Pass | Eat → open tashkeel editor on highlighted | Eat → next quick-pick |
| Shift+Tab | Pass | Eat → move highlight up | Eat → previous quick-pick |
| ↓ / ↑ | Pass | Eat → move highlight (wraps) | Eat → move in quick-picks |
| PageDown / PageUp | Pass | Eat → next/prev page (if > page size) | — |
| ← / → / Home / End / Delete | Pass | Eat → commit highlighted (no space) + **reinject** key | Eat → move focused letter (visual direction; `docs/05 §4.2`) |
| Esc | Pass | Eat → commit the **raw Latin** buffer as typed | Eat → close editor, back to list |
| Punctuation `, ; ? . ! : ( ) " …` | Eat → insert mapped punctuation (`docs/03 §6.6`) | Eat → commit highlighted, then insert mapped punctuation | Eat → commit vocalized, then punctuation |
| Shift+letter | as letter (uppercase kept for normalization) | as letter | Shift variants of mark commands |
| Ctrl/Alt/Win combos | Pass | Commit highlighted (no space) + **reinject** | Commit vocalized + reinject |
| Mode toggle (default Ctrl+Space) | Preserved key → toggle Arabic/Latin | Commit highlighted, then toggle | Commit vocalized, then toggle |

Latin mode: every printable key ⇒ Eat → insert the Latin-layout character directly
(`ITfInsertAtSelection::InsertTextAtSelection`, `TF_IAS_NOQUERY`), no composition, no popup. All
other keys pass. Mode toggle works as above.

### 5.3 Commit-then-pass (was: commit-and-reinject)
Used when a key must reach the app *after* we finalize the composition (arrows, Home/End, Delete,
Ctrl/Alt combos). `OnTestKeyDown` returns eaten; `OnKeyDown` requests the commit edit session and then
returns **not eaten** (`pfEaten = FALSE`), so the host processes the original key itself. No `SendInput`:
synthesized keys are lost under UIPI and race with the host's own queue. `T3A_REINJECT_MAGIC` stays
reserved (§13 RTL assist).

## 6. Latin layout translation (key → character)

### 6.1 Algorithm (in `t3a-tip::keymap`)
```
scan = (lParam >> 16) & 0xFF;  ext = (lParam >> 24) & 1
hkl  = config.latin_layout_hkl()          // resolved once per config load, see 6.2
vk_l = MapVirtualKeyExW(scan | (ext ? 0xE000 : 0), MAPVK_VSC_TO_VK_EX, hkl)
state = GetKeyboardState()                // copy; clear VK_CONTROL/VK_MENU unless AltGr combo
n = ToUnicodeEx(vk_l, scan, state, buf, 4, wFlags = 0x4 /* don't change kernel kbd state */, hkl)
n == 1 && !is_control(buf[0])  ⇒ printable char buf[0]
otherwise ⇒ not printable (pass unless in the key table)
```
Why scan codes: the thread's active HKL is Arabic, so the `vk` TSF hands us is the Arabic layout's
VK. Re-deriving the VK from the **scan code** through the user's Latin layout makes AZERTY/QWERTZ
users get exactly the characters printed on their keys.

Numpad: detect by `vk` in `VK_NUMPAD0..=VK_NUMPAD9` (before translation) ⇒ literal digit.

### 6.2 Choosing the Latin layout
`config.typing.latin_layout = "auto" | "<KLID>"` (e.g. `"0000040C"` French). `auto` =
first HKL from `GetKeyboardLayoutList` whose primary language is not Arabic/Farsi/Urdu/Hebrew;
if none, the built-in US mapping table (`keymap::US_FALLBACK`, scan code → (normal, shift) chars).
Never call `LoadKeyboardLayout` (it can add layouts to the user's list); only use HKLs already loaded
in the list, else the built-in table.

Dead keys: v1 ignores dead-key composition (the spacing accent is produced). Documented limitation.

### 6.3 Spike S2 — can the base keyboard under our profile be Latin?
Hypothesis: registering each profile with `hklSubstitute = MAKELONG(langid, 0x0409)` (e.g.
`0x04090401` = "Arabic language, US layout") makes Windows use a Latin physical layout while
Type3arabi is active, so (a) fields where IMEs are disabled (password boxes) receive Latin characters,
and (b) apps still see an **Arabic input language** (keeps Word/Outlook auto-RTL).
Test: register with and without substitute; in Notepad, a Win32 password box, Chrome password field,
Word: check `GetKeyboardLayout(0)`, the characters produced in password fields, and Word's paragraph
direction switching. Record in `docs/spikes/S2-base-layout.md`.
- If S2 **passes**: keep eating printable keys anyway (consistency), ship with the substitute HKL,
  and add Settings → "Latin layout" writes the substitute via `ITfInputProcessorProfiles::SubstituteKeyboardLayout`
  (admin-elevated helper, M7) for AZERTY/QWERTZ users.
- If S2 **fails**: ship with `hklSubstitute = 0`; document "password fields: switch keyboard with Win+Space".
- **Current state (2026-09-23):** `hklSubstitute = 0`. S2 has **not** been run (the earlier write-up in
  `docs/spikes/S2-base-layout.md` is not backed by code or evidence). Known effect: in password fields,
  where TSF disables keyboard TIPs, keys produce Arabic 101 characters until S2 is done.

## 7. Context gating (when to be passive)

Compute `ContextMode` on focus change and on composition start, cache per context:

| Condition | Mode |
|---|---|
| No focused context / context read-only (`TF_SD_READONLY` in `ITfContext::GetStatus`) | **Off** (eat nothing) |
| Input scope contains `IS_PASSWORD`, `IS_PIN`, `IS_NUMBER`, `IS_NUMBER_FULLWIDTH`, `IS_DIGITS`, `IS_TELEPHONE_FULLTELEPHONENUMBER`, `IS_TELEPHONE_LOCALNUMBER`, `IS_TELEPHONE_AREACODE`, `IS_TELEPHONE_COUNTRYCODE`, `IS_CURRENCY_AMOUNT`, `IS_DATE_*`, `IS_TIME_*` | **Latin** (insert Latin chars, no transliteration, no learning) |
| Input scope contains `IS_EMAIL_SMTPEMAILADDRESS`, `IS_EMAIL_USERNAME`, `IS_URL`, `IS_LOGINNAME` | **Latin** by default (config `typing.latin_in_url_email = true`) |
| Input scope contains `IS_PRIVATE`, or `secure_mode`, or `app_container` | **Arabic, no learning** (user store read-only) |
| Excluded exe / `disabled` after panic | **Off** |
| else | **Arabic** or **Latin** per mode compartment |

Input scopes: read `GUID_PROP_INPUTSCOPE` property of the context's selection range →
`ITfInputScope::GetInputScopes`. Failure ⇒ treat as no scope.
Implementation (2026-09-25, `win/context.rs::input_scopes`, `keyrouter::classify_scopes`): read in a synchronous
read-only edit session when a character key arrives outside a composition, cached for the word. Password / PIN /
number / phone / date / time / amount ⇒ Latin (the TIP inserts the Latin characters, nothing is learned); URL /
e-mail / login name ⇒ Latin while `typing.latin_in_url_email`; `IS_PRIVATE` ⇒ Arabic without learning. Verified:
unit tests for the classification; the harness exercises the read at every word start (RichEdit reports no scope
value — GetValue fails — which correctly means "no scope"); real apps that report scopes (browser password fields)
need a manual check.

## 8. Composition & edit sessions

- All document changes happen inside `ITfContext::RequestEditSession(tid, session, TF_ES_READWRITE | TF_ES_ASYNCDONTCARE)`.
  Check the returned `hrSession`; if it indicates async scheduling, the session will run later — the
  engine state is already updated, so the session applies the *latest* state (sessions read state
  when they run, never capture stale text).
- **Ordering and liveness** (fixed 2026-09-25 after the Owner saw the diacritics editor stop answering): a session is
  requested synchronously when none is queued, else (or when TSF refuses a sync lock) with `TF_ES_ASYNC`. A session that
  already ran is never queued again (a failed sync session used to be re-queued as an empty one that never counted
  down, leaving every later edit queued). Queued sessions are counted by a token that is released when the session
  runs *or* when TSF discards it.
- **Dead or foreign compositions**: before routing a key, a composition the host ended while our state was busy is
  dropped, and a composition living in another context than the key's (another field of the same window) is
  finalized. `Preview` restarts the composition when `SetText` on it fails, and always refreshes the popup;
  `Commit` inserts the word at the caret when its composition is gone. Recoveries write one rate-limited line (no text)
  to the error log.
- **Caret moved out of the word** (`ITfTextEditSink`, advised on the context we compose in): when an edit ends with
  the selection outside our composition (a click elsewhere in the same field, the app moving the caret), the word is
  finalized as shown and typing continues at the new caret. RichEdit ends the composition itself on a click; other
  hosts may not, and then the next keys used to keep editing the word at its old place.
- **Popup mouse capture**: only while dragging across the editor's letters, released when the popup hides (a
  capture held by a hidden popup would swallow every click in the app).
- **Settings tab**: `CreateProcessW` (no inherited handles), not `ShellExecuteW`, which blocked the host's UI thread
  ~0.3 s.
- **Safe passthrough** (R2): after a caught panic the popup is hidden and the composition ended once (edit sessions
  still run for that), then the TIP does nothing more in that process.
- **Start**: `ITfContextComposition::StartComposition(ec, insertionRange, self_as_ITfCompositionSink)`,
  where insertionRange = current selection (via `ITfInsertAtSelection::InsertTextAtSelection(ec, TF_IAS_QUERYONLY, …)`).
- **Update**: `composition.GetRange()` → `SetText(ec, 0, preview)` → set `GUID_PROP_ATTRIBUTE` on the
  range to our display attribute atom (`ITfCategoryMgr::RegisterGUID` once per activation) → collapse
  selection to the end of the range (`SetSelection`).
- Inline preview text = `config.typing.inline_preview`: `"arabic"` (default: the highlighted
  candidate's display string) or `"latin"` (the raw buffer).
- **Commit**: SetText(final string) on the composition range → clear the attribute property →
  collapse selection to end → `EndComposition(ec)` → if a trailing space/punctuation is due, insert
  it with `InsertTextAtSelection(ec, 0, …)` in the same session.
- **Cancel** (buffer emptied by Backspace): SetText(ec, 0, "") then EndComposition.
- `OnCompositionTerminated` (app/TSF ended it, e.g. focus loss, app clicked elsewhere): the text
  already in the range stays (it is the preview). Reset engine session, hide popup, **no learning**.
- `OnEndEdit(ctx, ecReadOnly, editRecord)`: if `editRecord.GetSelectionStatus()` changed and the edit
  was not ours (`self.in_own_session == false`) and the new selection is outside the composition range
  ⇒ finalize composition per `config.typing.commit_on_focus_loss` (`"preview"` default = keep what is
  shown; `"latin"` = replace with raw Latin). Also clear the re-edit anchor.

Display attributes:
- Composing: `TF_DISPLAYATTRIBUTE{ crText: TF_CT_NONE, crBk: TF_CT_NONE, lsStyle: TF_LS_DOT, fBoldLine: FALSE, crLine: TF_CT_NONE, bAttr: TF_ATTR_INPUT }`.
- Tashkeel editing: same with `lsStyle: TF_LS_SOLID, fBoldLine: TRUE, bAttr: TF_ATTR_TARGET_CONVERTED`.

## 9. Hosting the popup

- **Owner window**: `ITfContextView::GetWnd`; if it fails or is null, `GetFocus()` (Microsoft guidance).
- **Window**: class `T3A_Popup`, styles `WS_POPUP`, ex-styles `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST`,
  class style `CS_DROPSHADOW`. Handle `WM_MOUSEACTIVATE → MA_NOACTIVATE`. Windows 11: `DwmSetWindowAttribute(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUNDSMALL)`.
  Never call `SetFocus`/`SetForegroundWindow`. Do **not** use `WS_EX_LAYOUTRTL` (we lay out RTL ourselves).
- **Position**: in the same edit session after updating text, `ITfContextView::GetTextExt(ec, compositionRange, &rect, &clipped)`.
  `TF_E_NOLAYOUT` ⇒ keep previous position, wait for `ITfTextLayoutSink::OnLayoutChange`, then re-query.
  The same for an answer that is the empty rect at the origin or lies on no monitor. "Previous" = the last
  position the app reported for the focused field (forgotten on a focus change); only when there is none yet does
  the popup use the caret (`GetGUIThreadInfo`) or the pointer. A `Relayout` never uses those fallbacks, and the
  diacritics editor's previews (marks only, the word does not move) keep the popup where it is. Chrome (Google
  Docs) answers `TS_E_NOLAYOUT` after every edit until the page reports its character bounds; the pointer
  fallback moved the editor from under the mouse just before a click, so the click hit nothing (D67).
- **Following layout changes** (`OnLayoutChange` → a `Relayout` edit session that re-reads `GetTextExt` and moves
  the popup only if the rectangle changed). A notification must never be able to feed itself: in IMM32 apps
  (Avalonia, Qt 5, Java, SDL… bridged by CUAS) `GetTextExt` is answered by asking the app's IME window and is
  **reported as a layout change**, right after our session and before the app's message loop runs again.
  Following it unconditionally looped forever inside TSF's async queue: 100% CPU, black popup, frozen app
  (Subtitle Edit 5.2, 2026-10-05, STATUS D65). Rules: ignore notifications while one of our edit sessions runs;
  at most one `Relayout` queued; after a `Relayout` that found **no move**, ignore notifications until the
  app's message loop delivers a marker posted to our popup (only echoes can arrive before it; a real move comes
  with the app's own messages); and at most 8 `Relayout`s per shown word (reset by each preview) as a hard stop.
  Gate: `imm32_harness` (docs/08 §1).
  Placement rule (screen coords, per-monitor work area from `MonitorFromRect`):
  popup's **right edge aligned to the composition's right edge** (RTL), top = rect.bottom + 2 px;
  if it overflows the bottom → place above (bottom = rect.top − 2); clamp horizontally into the work area.
  Touch keyboard: query `IFrameworkInputPane::Location`; if the popup would intersect it, place above.
- **DPI**: scale all metrics by `GetDpiForWindow(owner) / 96`. Do not declare DPI awareness in the DLL
  (we run at the host's awareness, per Microsoft guidance); for per-monitor-aware hosts, handle
  `WM_DPICHANGED` on our popup.
- **Light dismiss events**: `NotifyWinEvent(EVENT_OBJECT_IME_SHOW / EVENT_OBJECT_IME_HIDE / EVENT_OBJECT_IME_CHANGE, hwnd, OBJID_CLIENT, CHILDID_SELF)`
  on show / hide / move-or-resize.
- **UILess mode**: before showing, `ITfUIElementMgr::BeginUIElement(candidateElement, &show, &id)`.
  If `show == FALSE` (games, full-screen, search pane) do not show our window; keep the UIElement
  updated (`UpdateUIElement(id)`) and implement `ITfCandidateListUIElementBehavior`:
  `GetCount/GetSelection/GetString/GetPageIndex/SetPageIndex/GetCurrentPage/SetSelection/Finalize/Abort`.
  `EndUIElement(id)` when the list closes. Same for the "uiless_only" activation flag.
- **Accessibility**: the popup exposes a UIA provider (`t3a-ui::uia`): list element with
  `UIA_AutomationIdPropertyId = "IME_Candidate_Window"` (conversion list) — use
  `"IME_Prediction_Window"` only for a completions-only list; raise `UIA_MenuOpenedEventId` / `UIA_MenuClosedEventId`;
  each item's `Name` = candidate text; selection change raises `UIA_SelectionItem_ElementSelectedEventId`
  with `IsSelected = TRUE`. `HelpText` = dialect/kind hint (e.g. "Latin", "⁧اقتراح⁩").

## 10. Mode (Arabic ↔ Latin), toggle key, tray mode icon

- State (implemented 2026-12-04): each text service keeps `arabic_mode`; with `general.mode_scope = "global"`
  (default) it also joins Type3arabi's own global compartment `GUID_COMPARTMENT_MODE` (ids.rs;
  `ITfThreadMgr::GetGlobalCompartment`, VT_I4 1 = Arabic, 0 = Latin letters; shared by every process of the
  session). Every mode change writes it; `ITfCompartmentEventSink::OnChange` applies another app's change (a word
  being typed there is kept as shown first) and repaints the icon. An empty compartment (VT_EMPTY) is not Latin.
  `"per_app"` skips the compartment. Harnesses isolate it per process (`T3A_MODE_ISOLATE`).
- Tray mode icon (**restored 2026-12-03**, Owner decision after GitHub issue #1; supersedes the 2026-09-25 removal,
  O13). `win/langbar.rs`: `ModeButton` (`ITfLangBarItemButton`, `ITfLangBarItem`, `ITfSource`) with
  `GUID_LBI_INPUTMODE`, style `BTN_BUTTON | SHOWNINTRAY` — the only item the Windows 8+ input indicator shows, next to
  the language. Documented TSF only: added through `ITfLangBarItemMgr`, `GUID_TFCAT_TIPCAP_SYSTRAYSUPPORT`
  registered (dll.rs); no `Shell_NotifyIcon`, no extra process, no hooks (R5).
  - **On/off:** `[appearance] tray_icon` (docs/13, default `true`). Added in `ActivateEx` when on; whenever the TIP
    re-reads a changed config (start of a word, thread focus) it adds or removes the item to match (`sync_tray`),
    outside any state borrow. Removed in `Deactivate` (which also breaks the button → service reference cycle).
  - **Icon** `102` ⁧ع⁩ (Arabic) / `103` A (Latin), Microsoft's black-and-white IME icon style
    (`res/make_icons.py`); `GetIcon` returns a new icon of `SM_CXSMICON` (×1.25 on the secure desktop). Every mode
    change (toggle key, Shift tap, click, menu) calls `OnUpdate(ICON|TOOLTIP|TEXT)`.
  - **Tooltip** says what a click does and names the toggle key: "Type3arabi · Arabic (⁧ع⁩) · Click: Latin keyboard ·
    Ctrl+Space: Latin letters" / "Type3arabi · Latin letters (A) · Click or Ctrl+Space: Arabic" (none ⇒ no key
    part). Arabic UI: «⁧اكتب عربي · عربي (ع) · نقرة: اللوحة اللاتينية · ⁦Ctrl+Space⁩: حروف لاتينية⁩».
  - **Left click** (`traymenu::left_click`; `OnClick` runs in the focused app's thread): on ⁧ع⁩, hand the app over to
    Windows' Latin keyboard — `traymenu::latin_layout` picks English first, else the first non-Arabic loaded layout,
    and the TIP posts `WM_INPUTLANGCHANGEREQUEST` to the root of the thread's focus window (else the foreground
    window), the request Windows' own switcher makes (R6). The mode stays Arabic for the way back; no Latin keyboard
    ⇒ Latin letters. On A, back to Arabic. A word being typed is kept as shown first. (Owner 2026-12-04; tsf_harness
    `check_click_hands_off`.)
  - **Right click** opens a native popup menu (`TrackPopupMenuEx`, `TPM_RETURNCMD`; owner = the thread's focus
    window, else a temporary invisible popup of ours). One language, chosen from the Windows display language
    (`GetUserDefaultUILanguage`), never bilingual lines. Arabic ⇒ Arabic labels and right to left through
    `MFT_RIGHTORDER` on every item, set with `SetMenuItemInfoW` (`AppendMenuW` ignores it). Not combined with
    `TPM_LAYOUTRTL` or a mirrored owner: each mirrors on its own, and two of them mirror the menu back to left to right
    (screenshots 2026-12-03, `docs/evidence/tray-menu-{ar,en}-2026-12-03.png`; `T3A_TRAY_UI=ar|en` forces a language
    for the harness). The items are data (`traymenu.rs`, portable, unit-tested). Layout (docs/05 §6): mode radios
    (Arabic / Latin letters, the toggle key on the other mode's row) · Latin keyboard (Windows) · Dialect ▸ · Typing ▸ · Diacritics ▸ · Learning ▸ ·
    Typing shortcuts… (starts Settings with `--page shortcuts`) · Settings… · Hide this icon.
  - **Setting changes from the menu** are written by the TIP itself: read the newest `config.toml`, change one key,
    write `config.toml.tip-tmp` and rename (the same `Config::to_toml` the Settings app uses), then apply it to this
    session at once (a word being typed is kept as shown first); other apps pick it up at their next word (mtime check). Not on the keystroke path (R3).
    In AppContainer apps and on the secure desktop every item except the mode radios is greyed (no file writes or
    process starts there, R7).
  - **Hide this icon** writes `tray_icon = false` and removes the item; Settings → Keyboard shortcuts → Switching
    turns it back on (docs/05 §6).
  - The icon shows the shared mode (above); with `"per_app"`, the focused app's.
- Toggle hotkey: `ITfKeystrokeMgr::PreserveKey(tid, GUID_PRESERVED_TOGGLE, TF_PRESERVEDKEY{uVKey, uModifiers}, "Toggle Arabic/Latin")`.
  Default `Ctrl+Space` (`VK_SPACE`, `TF_MOD_CONTROL`). Config accepts `"Ctrl+Space" | "Shift+Space" | "Ctrl+Shift+Space" | "ShiftTap" | "none"`.
  `ShiftTap` = press and release Shift alone within 300 ms with no other key: implemented in the key-up path, not as a preserved key
  (`keyrouter::shift_tap`, armed in OnTestKeyDown, fired in OnTestKeyUp; implemented 2026-09-25 — the option existed
  in Settings before but did nothing).

## 11. Global activation hotkey (companion `t3a-hotkey.exe`)

Purpose: from **any** keyboard (e.g. English US), one customizable shortcut switches the foreground app
to Type3arabi, and pressing it again switches back. The TIP itself cannot do this (it is not loaded
while another keyboard is active).

- Process: `t3a-hotkey.exe`, one hidden top-level window (never shown; it owns the switch icon's menu and receives
  `TaskbarCreated`; message-only before 1.1.5 — Settings looks for both), started at logon via
  `HKLM\Software\Microsoft\Windows\CurrentVersion\Run` (installer); it stays running for the keyboard-list tidy-up
  (§2 step 4), registers the hotkey only if `general.global_hotkey_enabled = true`, and shows the switch icon
  (§11.1) if `appearance.switch_icon = true`. With all three off it exits after the sign-in checks (≤ 3 min). Idle cost: blocked in
  `GetMessageW` between 5-minute timer ticks that make one user32 call (~1–2 MB).
- `RegisterHotKey(msgWnd, 1, mods | MOD_NOREPEAT, vk)`; default **Ctrl+Alt+A** (configurable). If
  registration fails, write `hotkey_conflict = true` into `%LOCALAPPDATA%\Type3arabi\state.toml` so Settings can show it.
- On `WM_HOTKEY`: `fg = GetForegroundWindow()`, `cur = GetKeyboardLayout(GetWindowThreadProcessId(fg))`.
  - If `PRIMARYLANGID(LOWORD(cur)) == LANG_ARABIC` ⇒ switch back: `PostMessageW(fg, WM_INPUTLANGCHANGEREQUEST, 0, last_non_arabic_hkl)`
    (none remembered ⇒ English first, else the first non-Arabic layout: `latin_hotkey_target`).
  - Else remember `last_non_arabic_hkl = cur` and post the Arabic HKL whose language has Type3arabi enabled.
- **Spike S3** validates, in this order, and records which works on Win10 22H2 and Win11 24H2,
  with "Let me use a different input method for each app window" both on and off:
  (a) `WM_INPUTLANGCHANGEREQUEST` (activates the language's *default/last-used* input method — so
  S3 also checks `ILOT_DEFPROFILE`), (b) `ITfInputProcessorProfileMgr::ActivateProfile(TF_PROFILETYPE_INPUTPROCESSOR, langid, CLSID, PROFILE, 0, TF_IPPMF_FORSESSION | TF_IPPMF_DONTCARECURRENTINPUTLANGUAGE)`
  from the companion, (c) whether Windows' own *Advanced keyboard settings → Input language hot keys*
  lists Type3arabi (zero-cost alternative; document it in the user guide either way).
- Limitation: UIPI blocks posting to elevated windows unless the companion is elevated; document.

### 11.1 Switch icon (implemented 2026-12-04; docs/05 §6.2)
- `switch_icon.rs`: `Shell_NotifyIconW` (`NOTIFYICON_VERSION_4`, brand icon 101, tooltip ≤ 127 units from
  `switcher::tooltip`), re-added on `TaskbarCreated`, removed when the setting goes off.
- Left click (`NIN_SELECT` / `NIN_KEYSELECT`): the click makes the taskbar or the overflow the foreground window, so
  the target is (a) the foreground window seen on the last `WM_MOUSEMOVE` over the icon, if under 15 s old — hovering
  does not change the foreground — else (b) the first window of the z-order that is visible, not minimised, not
  cloaked, not a tool / `NOACTIVATE` / `TRANSPARENT` overlay, not the shell (`switcher::is_shell_class`), not ours;
  ordinary windows before always-on-top ones. `SetForegroundWindow` (the click gives us the right), then 150 ms later
  (the overflow has closed) bring it in front again if needed (`AttachThreadInput` with the foreground thread for
  that call) and run the hotkey's switch on it. No hooks (R5). Verified on Windows 11 (2026-12-04, icon in the
  overflow): Notepad English → Type3arabi → English.
- Not done, by evidence: `ActivateProfile(…, TF_IPPMF_FORSESSION)` from the companion returned S_OK and changed
  nothing (2026-12-04); activating a TSF thread manager in the companion to set the shared mode hung its message
  loop — so the switch keeps the shared mode as it was.
- Right click: `TrackPopupMenuEx` with the documented foreground / `WM_NULL` steps; Arabic UI ⇒ Arabic labels,
  `MFT_RIGHTORDER`. "Hide this icon" writes `switch_icon = false` (temp file + rename) and removes the icon.

## 12. Surrounding context & re-edit

### 12.1 Context words for the LM
On composition start, in the edit session: clone the selection range, `ShiftStart(ec, -64, …)`,
`GetText` (≤ 64 UTF-16 units). Tokenize from the end: skip whitespace; take up to 2 Arabic words
(runs of U+0621–U+064A, U+0671–U+06D3 plus marks). Strip marks. Pass to `Session::set_context()`.
If reading fails, use the last ≤ 2 words this `TextService` committed in the same context.
Config `privacy.use_surrounding_text = false` ⇒ only our own commits. Never store this text.

### 12.2 Re-edit (Backspace undoes a conversion)
After each commit, store `ReEditAnchor { ctx, range (ITfRange covering the committed word + any trailing
space we inserted), latin, word, rank }`. Clear it on: any key other than Backspace, focus change,
foreign edit or selection change (`OnEndEdit` not ours), composition start.
On Backspace while idle with an anchor (`config.typing.reedit_backspace = true`):
1. If the anchor includes a trailing space and the caret is right after it: delete the space ourselves,
   shrink the anchor, keep it. (Behaves like a normal Backspace.)
2. Else if the caret is right after the word and the range text still equals `word`: replace the range
   with a new composition containing `latin`, restore the engine session for `latin`, open the popup with
   the previously committed candidate highlighted. Next Backspace edits the Latin buffer.
3. Else: pass the key.

## 13. RTL assist (opt-in, default off)
Apps decide paragraph direction. Registering under an Arabic LANGID already makes Office/Outlook and
many RichEdit hosts switch to RTL automatically. For plain `Edit`/`RichEdit` controls where users want
RTL, `apps.rtl_assist = true` makes the TIP send **Ctrl + Right-Shift** (the standard Windows
"right-to-left reading order" shortcut) once per context at the first composition start, only if the
focused window class is in `apps.rtl_assist_classes` (default `["Edit", "RichEdit20W", "RICHEDIT50W"]`)
and the text before the caret on the line is empty. Sent via `SendInput` with the reinject magic.

## 14. Functions
- `ITfFnConfigure::Show(hwndParent, langid, profile)`: if not AppContainer and not secure mode →
  `ShellExecuteW("open", "<install>\Type3arabi Settings.exe")` (looked up next to and above the DLL);
  else `E_NOTIMPL`. Windows calls this for the keyboard's options in its language settings and for
  "Properties" in the classic Text Services dialog.
- The candidate popup's **Settings tab** (docs/05 §3.1) starts the same app on click (`PopupEvent::Settings`),
  with the same rule: the tab is not drawn on the secure desktop or in AppContainer apps (`settings_allowed`,
  set at activation). The Settings window takes the focus, which finalizes the word as shown.
- `ITfFnReconversion` — reserved for M9 (reconvert selected Arabic word to its candidates).

## 15. Error handling & safe passthrough
- `guard()` catches panics ⇒ set process-wide `DISABLED: AtomicBool = true`, hide popup, end composition
  if possible (leave text), log `"{timestamp} panic in {method} v{version}"` (no payload, no user text).
- Every `windows::core::Result` error on the key path ⇒ return "not eaten" for that key (never swallow input).
- `DllCanUnloadNow` must be correct (object count + server locks) so apps can unload us.
- Hostile hosts: if `GetTextExt` consistently fails, keep working with the popup positioned at the
  caret from `GetGUIThreadInfo(hwndCaret, rcCaret)` fallback.

## 16. App quirks log
Maintained during M1/M4/M8 in `docs/app-quirks.md` (one row per app: symptom, cause, workaround, test).

## 17. Spikes owned by this doc
| Spike | Question | Budget | Exit |
|---|---|---|---|
| S1 | Scan-code translation gives correct chars for US, UK, French AZERTY, German QWERTZ under the Arabic HKL? | 0.5 day | Table of results + unit tests with recorded scan codes |
| S2 | Does `hklSubstitute` give a Latin base layout while keeping an Arabic input language? | 1 day | §6.3 decision |
| S3 | Global activation hotkey mechanism | 1 day | §11 decision |
| S4 | UIA candidate provider recognized by Narrator | 1 day | Narrator reads candidates |
| S5 | UILess mode in a full-screen DirectX game + Windows search box | 1 day | Candidates visible via host |
