# 05 — UX specification

Principles are in `docs/00 §4`. Key routing mechanics are in `docs/02 §5.2`; this doc defines what the
user sees and feels. All dimensions are in DIPs at 96 DPI (scale by DPI/96).

## 1. States

```
          type Latin char                    Tab / click ◌َ
 IDLE ───────────────────► COMPOSING ─────────────────────────► TASHKEEL
  ▲  ◄── Space/Enter/click commit ──┘  ▲  ◄──────── Esc ────────────┘
  │  ◄── Esc (commits raw Latin) ──────┘        Enter/Space/1-8 commit ──► IDLE
  └── Backspace right after a commit re-opens the word (RE-EDIT → COMPOSING)
 LATIN MODE (Ctrl+Space): keys type Latin directly, no popup. Tray icon shows "A".
```

## 2. Inline composition
- While composing, the app shows the **highlighted candidate** (Arabic) inline with a dotted underline,
  so the text appears in place, RTL, as you type (Yamli-like). Setting: inline shows Latin instead.
- In the tashkeel editor, the inline text shows the word with the marks chosen so far, solid underline.

## 3. Candidate popup

### 3.1 Anatomy (RTL; example buffer `mar7aba`, then `mar7ab` mid-word)
```
┌────────────────────────────────────────┐
│ ╰⚙╯ mar7aba                    [ شامي ] │  header: Settings tab · Latin buffer (LTR) · dialect badge (right)
├────────────────────────────────────────┤
│ ◌َ                             مرحبا  ▌│  row 1 = default (highlighted, accent bar on the RIGHT edge)
│                                 مرحبه  │
│                                 مرحبة  │
│ EN                             mar7aba │  raw Latin — ALWAYS the last visible row
├────────────────────────────────────────┤

 mid-word, buffer `mar7ab`:
│ ◌َ                               مرحب ▌│
│ ⋯                               مرحبا  │  completion (⋯ marker): the word continues beyond what was typed
│ ⋯                             مرحبتين  │
│ EN                              mar7ab │
├────────────────────────────────────────┤
│ مسافة: إدراج · Tab: تشكيل · Esc: لاتيني │  footer hints (auto: shown for the first 50 words)
└────────────────────────────────────────┘
```
- Arabic text right-aligned, reading direction RTL, via DirectWrite (`DWRITE_READING_DIRECTION_RIGHT_TO_LEFT`,
  `DWRITE_TEXT_ALIGNMENT_LEADING`).
- The **harakat button** `◌َ` (28×28) appears on the left end of the highlighted/hovered row; tooltip
  "⁧تشكيل⁩ – Add diacritics (Tab)".
- Row markers (left end, secondary color, 11 DIP): completion `⋯`, custom word `★`, raw Latin `EN`.
  Exact words, phrases, OOV: no marker.
- No row numbers (digits are letters in Arabizi).
- **Settings tab** (Owner 2026-09-25): a small tab hanging from the popup's top edge in the header's left corner
  (30×19 DIP, rounded bottom corners, keycap fill and outline), with the Windows settings glyph (Segoe MDL2
  Assets U+E713). Click → Type3arabi Settings. Hidden where no process may be started (secure desktop,
  AppContainer apps; docs/02 §14). List only; the tashkeel editor has none.

### 3.2 Metrics (defaults)
| Element | Value |
|---|---|
| Popup width | fit content, min 180, max 420 |
| Header height / font | 22 / Segoe UI 12, secondary color |
| Row height | 34 |
| Arabic candidate font | `appearance.font_family` (default "Segoe UI"), `appearance.font_size` 18 |
| Latin raw row font | Segoe UI 14 |
| Horizontal padding | 12 |
| Highlight | accent @ 18% alpha background + 3-px accent bar at the right edge |
| Corners / shadow | Win11 `DWMWCP_ROUNDSMALL`; `CS_DROPSHADOW` |
| Footer | 20 high, 11 DIP secondary; `appearance.footer_hints = "auto"|"always"|"never"` |
| Candidates per page | `typing.candidates_per_page` = 7 (5–9); paging shows `1/3 ▾` in the footer |

### 3.3 Colors (tokens)
| Token | Light | Dark | High contrast |
|---|---|---|---|
| bg | #FFFFFF | #23262F | COLOR_WINDOW |
| border | #D6DCE8 | #3B404D | COLOR_WINDOWTEXT |
| text | #0F1F3D (Deep Navy) | #F5F8FF (Soft Cloud) | COLOR_WINDOWTEXT |
| secondary | #5B6478 | #A3AABB | COLOR_GRAYTEXT |
| accent | #1F5BFF (Primary Blue) | #4A7DFF | COLOR_HIGHLIGHT (+ COLOR_HIGHLIGHTTEXT for text) |
Brand palette (Owner brand kit, 2026-09-24; was Windows greys + the Windows accent). The website's popup replica
(`website/src/styles.css`, `--p-*`) uses the same tokens and the same blends (selection = accent at 12 % over bg).
Theme: `appearance.theme = "system"` reads `AppsUseLightTheme`; High Contrast via `SPI_GETHIGHCONTRAST` overrides.

### 3.4 Placement
Below the composition, right edges aligned (RTL), flip above near the screen bottom, avoid the touch keyboard
(`docs/02 §9`). The popup never takes focus and never covers the composition text.

### 3.5 Mouse (implemented 2026-09-23, Owner request)
- The popup never takes focus (`MA_NOACTIVATE`): clicking it keeps the app's caret and composition.
- Click a row = same as Space on that row (commit + space unless article-join). The raw-Latin row too.
- Wheel over the list = move the highlight (up = previous, down = next), like ↑/↓.
- Clicking outside = the app handles it; the composition is finalized as shown (`docs/02 §8`).
- Backlog: hover highlight; a `◌َ` button per row opening the tashkeel editor for that row.

### 3.6 Keyboard (user-facing summary; authoritative table in `docs/02 §5.2`)
| Key | Action |
|---|---|
| Space | insert highlighted + space |
| Enter | insert highlighted, no space |
| ↓ ↑ / Shift+Tab | move highlight (wraps) · PgDn/PgUp pages |
| Tab | diacritics editor for the highlighted word |
| Ctrl+Enter | insert highlighted **with harakat from your vowels** (`3allam` → ⁧عَلَّم⁩) |
| Esc | insert exactly what you typed in Latin |
| Shift+Space | insert exactly what you typed in Latin, plus a space (no need to scroll to the Latin row) |
| Backspace | edit the Latin; right after inserting a word, Backspace brings the word back for re-choosing |
| , ; ? | insert word, then ، ⁧؛ ؟⁩ |
| Ctrl+Space | Arabic ⇄ Latin typing |
| Numpad digits | always numbers |

Tab, Ctrl+Enter, Shift+Space and Ctrl+Space are user-editable (`docs/13 [keys]`, `general.mode_toggle`, which also
offers a lone Shift tap);
Settings refuses shortcuts that Windows or nearly every app already use, and says why ("used by Windows to copy
(Ctrl+C)", Win+Shift+S, Alt+Tab…; `t3a_engine::config::reserved_shortcut`); the hotkey companion never registers one
either, even from a hand-edited config;
the footer shows the current keys as keycaps: `Space إدراج · Tab تشكيل · Shift+Space لاتيني`.

## 4. Tashkeel (diacritics) editor — inside the same popup

### 4.1 Anatomy (example word ⁧شكراً⁩; revised 2026-09-23 per Owner review)
```
┌────────────────────────────────────────────────────────────────────────┐
│ [✕ مسح الكل]                           [② شَكَراً]  [① شُكْراً ✦من كتابتك] │  clear-all button (left),
├────────────────────────────────────────────────────────────────────────┤  quick-pick chips (RTL)
│                              ش ك را                                    │  the word, 42 DIP; every
│                              ▔▔ ▔▔                                     │  SELECTED letter has a tinted
│                                 ‾‾                                     │  box, the FOCUSED one an
├────────────────────────────────────────────────────────────────────────┤  underline
│ ┌────┐┌────┐┌────┐┌────┐┌────┐┌────┐┌────┐┌────┐┌────┐┌────┐            │
│ │ ◌َ  ││ ◌ُ  ││ ◌ِ  ││ ◌ْ  ││ ◌ّ  ││ ◌ً  ││ ◌ٌ  ││ ◌ٍ  ││ ◌ٰ  ││ ✕  │            │  palette cell = 3 rows:
│ │فتحة││ضمة ││كسرة││سكون││شدة ││تنوين││تنوين││تنوين││ألف ││مسح │            │  mark on ◌ (30 DIP),
│ │    ││    ││    ││    ││    ││ فتح ││ ضم ││ كسر ││خنجرية│    │            │  Arabic name (wraps),
│ │ [a]││ [u]││ [i]││ [o]││ [w]││ [A]││ [U]││ [I]││ [^]││ [x]│            │  key as a keycap
│ └────┘└────┘└────┘└────┘└────┘└────┘└────┘└────┘└────┘└────┘            │  (first cell at the right)
├────────────────────────────────────────────────────────────────────────┤
│      [← →] حرف   [Shift+← →] تحديد   [Enter] إدراج   [Esc / Tab] رجوع      │  keycap hints, RTL
└────────────────────────────────────────────────────────────────────────┘
```
Letters in Arabic are joined, so letter "cells" are rectangles drawn behind each letter's shaped glyph
cluster, never separated glyphs. Implementation (GDI): the right edge of letter k is the shaped width of the
word up to and including k, measured with a trailing ZWJ so the letter keeps its joining form. Mixed
Arabic/Latin labels are laid out piece by piece (keycap + Arabic label) instead of relying on GDI bidi.

### 4.2 Navigation and selection
- The editor opens with the **first letter** (rightmost) focused and selected — visibly highlighted.
  → moves focus visually right (logically previous), ← visually left (logically next); Home/End = first/last.
- **Selection** (Owner request 2026-09-23): marks apply to *every selected letter*.
  Shift+← / Shift+→ extend the selection; mouse: click = select that letter, Ctrl+click = add/remove,
  Shift+click or drag = range. Plain arrows collapse the selection to the focused letter.
- With one letter selected, a vowel, sukun or tanween **auto-advances** to the next letter; shadda and dagger
  alif stay (so `w` then `a` gives shadda+fatha on the same letter). With several selected, focus stays.
- **⁧مسح الكل⁩** (clear all) at the top removes every mark from every letter; `x` clears the selected letters.
- Mouse: click a palette cell = press its key; click a chip = that quick pick.

### 4.3 Mark keys (mnemonics shown in the palette)
| Key | Mark | Why |
|---|---|---|
| `a` | fatha َ | the vowel you type |
| `u` | damma ُ | |
| `i` | kasra ِ | |
| `o` | sukun ْ | sukun looks like a small **o** |
| `w` | shadda ّ (toggle) | shadda looks like a small **w** |
| `A` / `U` / `I` (Shift) | tanween ً ٌ ٍ | "double vowel" |
| `^` | dagger alif ٰ | |
| `x`, Delete, Backspace | clear marks on the focused letter (Backspace on a bare letter = back to the list) | |
| `1`–`8` | insert quick pick N | |
| ↑ ↓ | move through quick picks, Enter inserts | |
| Enter / Space | insert the edited word (Space adds a space) | |
| Esc | back to the candidate list (edits discarded) | |
| Tab (the open-editor key) | back to the candidate list, like Esc (Owner, 2026-09-25) | Shift+Tab: previous quick pick |
| any other letter or digit | insert the edited word, then start a new word with that key (typing is never swallowed; fix 2026-09-25) | |
| Ctrl/Alt shortcuts | insert the edited word, then the app gets the shortcut | |
Validity: marks allowed on every letter except ⁧ا⁩ and ⁧ى⁩ (⁧ا⁩ accepts only fathatan, rendered per tanween style);
one vowel/sukun/tanween per letter (new replaces old); shadda combinable with a vowel/tanween.
Invalid key ⇒ brief palette flash, no change.

### 4.4 Quick picks
Order: ① vowel-derived harakat (badge "⁧من كتابتك⁩ / from your typing") when it differs from the others,
then corpus variants by probability (`docs/03 §10.5`). Max 8.

## 5. Critical diacritics by default (no user action)
- **⁧اللّه⁩** and its family (⁧والله، بالله، لله، اللهم⁩…) styled per Settings → Diacritics (default shadda). Typing
  `allah` shows: ⁧اللّه⁩, ⁧الله⁩, (other styles), …
- **Adverbial tanween**: ⁧شكراً، جداً، أهلاً، طبعاً، عفواً، أبداً، مثلاً⁩ (data-driven list).
- Nothing else gets marks automatically; everything else is one Tab away.

## 6. Tray mode icon (restored 2026-12-03, GitHub issue #1; docs/02 §10)
Why: each app remembers its own mode, so a user can land in Latin without knowing it; new users do not know the
toggle key; a right-click menu is the quickest way to the common settings. Least intrusive form: no extra icon of
our own — the mode icon sits inside Windows' own input indicator, only while Type3arabi is the active keyboard, and
one click in its menu hides it for good.
- Icon **⁧ع⁩** (Arabic) / **A** (Latin letters) next to the language in the taskbar. The tooltip says what a click
  does and names the key: "Type3arabi · Arabic (⁧ع⁩) · Click: Latin keyboard · Ctrl+Space: Latin letters".
- **Left click on ⁧ع⁩ hands the app over to Windows' own Latin keyboard** (English first, else the first non-Arabic
  keyboard), so the writing direction, the caret and the app's language follow (Owner, 2026-12-04: Latin letters
  typed through Type3arabi kept Arabic's direction). Left click on **A** (Latin letters, reached with Ctrl+Space or
  the menu) comes back to Arabic. A user with no Latin keyboard installed gets Latin letters instead.
- Right-click menu, one language (Arabic labels, right-to-left, when Windows is in Arabic), grouped, nothing else:
  ```
  ● Arabic                     ع
  ○ Latin letters              A    Ctrl+Space
    Latin keyboard (Windows)        Click
  ───────────────
  Dialect          ▸  Automatic / Levantine / Egyptian / Gulf / Iraqi / Maghrebi / Standard Arabic
  Typing           ▸  Word completions ✓ · Join «ال» with the next word ✓ · Arabic punctuation ، ؛ ؟ ✓ ·
                      Eastern Arabic numerals ٠١٢٣ · Backspace reopens the last word ✓
  Diacritics       ▸  اللّه / اللَّه / اللّٰه / الله (radios) · Automatic tanween (شكراً) ✓ · Simple hamza (اكتب)
  Learning         ▸  Learn from my choices ✓ · Put my last choice first ✓
  ───────────────
  Typing shortcuts…
  Settings…
  ───────────────
  Hide this icon
  ```
- A menu change applies at once in this app and from the next word in every other app; Settings (if open and not
  edited) shows it when it gets the focus.
- "Typing shortcuts…" opens Settings on that page (`--page shortcuts`). In sandboxed (AppContainer) apps and on the
  secure desktop only the mode radios are active.
- Settings → Keyboard shortcuts → Switching: "Show the ⁧ع⁩ / A mode icon in the taskbar" (on by default); this is how
  a hidden icon comes back.
- **One mode for all apps** (`general.mode_scope = "global"`, default): Arabic / Latin letters changed in one app
  (key, click, menu) changes it in every app using Type3arabi, as Windows does for its own input methods since
  Windows 8; `"per_app"` keeps a mode per app.

### 6.1 Tray standards (2026-12-04; research: `docs/research/tray-ime-practices-2026-12.md`)
Every tray change is checked against these. Each line names the finding it rests on.
1. **The mode lives in Windows' input indicator only** (`GUID_LBI_INPUTMODE`, black-and-white, 20 px on the secure
   desktop). Our own notification icon (§6.2) switches keyboards; it never shows the mode. (IME requirements;
   SampleIME, Mozc, CorvusSKK.)
2. **The mode follows the user across apps** by default (§6 above). (Windows 8+ per-user input; issue #1;
   complaints about Microsoft Japanese IME's per-app mode.)
3. **A click acts on the app the user is typing in**, and on the real keyboard: ⁧ع⁩ → Windows' Latin keyboard, never
   Latin letters dressed as Arabic. (Owner report 2026-12-04.)
4. **The icon always tells the truth**: repainted from every mode change, including another app's
   (`ITfCompartmentEventSink`).
5. **Teach keys passively**: tooltips and menu rows name the keys; no pop-ups on mode changes or window switches,
   no centre-screen ⁧ع⁩/A flash. (Notification guidance; あ/A complaints.)
6. **Someone who knows no shortcut can still get to Type3arabi**: the switch icon (§6.2), on by default
   (Owner, 2026-12-04, over the research's opt-in suggestion), always removable from its own menu and from
   Settings. Windows puts new notification icons behind ^ and only the user can pin one; we never force or nag.
7. **Short menus** (≤ ~12 top-level rows); every change in them applies to all apps, never "this app only".
8. **One label language** per menu and tooltip: the Windows display language (Arabic → Arabic, right to left).
9. **Opt-out everywhere**: "Hide this icon" in each menu, and a switch for each icon in Settings.
10. **Sandboxed apps and the secure desktop**: only the mode items work (no file writes, no process starts; R7, R9).
11. **Never**: the floating language bar, writing Windows' input settings (R6), hooks to track windows (R5), forcing
    an icon visible, a toast per mode change, network or telemetry (R5, R10).

### 6.2 Switch icon (companion, `appearance.switch_icon`)
Why: the ⁧ع⁩ / A icon exists only while Type3arabi is already the keyboard, so a new user who knows neither
Win+Space nor Ctrl+Alt+A has nothing to click (GitHub issue #1; Owner 2026-12-04).
- The companion (`t3a-hotkey.exe`, started at sign-in) shows the Type3arabi icon in the notification area, whatever
  keyboard is active. Tooltip: "Type3arabi: click to type Arabic, click again to switch back (Ctrl+Alt+A)".
- **Left click**: back to the app the user was in, switched to Type3arabi; if it already uses Type3arabi, back to
  its previous keyboard (English first). The same switch as the global hotkey.
- **Right click**: Switch to or from Type3arabi (Ctrl+Alt+A) · Typing shortcuts… · Settings… · Keep icon always visible in
  taskbar… · Hide this icon.
- New icons start behind the ^ arrow, and only the user can move one out (Microsoft: "Only the user can promote an
  icon from the overflow"). So we never write Windows' undocumented `NotifyIconSettings\IsPromoted`, never nag, and
  give two doors to Windows' own page (`ms-settings:taskbar` → Other system tray icons → Type3arabi): "Keep icon
  always visible in taskbar…" in its menu, which opens the Settings app's guide page (`--page icon`): three numbered
  steps, a button to Windows' page, and a line that turns to "✓ Done" by itself once Windows records the icon as
  shown (read-only check of `NotifyIconSettings\IsPromoted` for the installed exe). Windows' page opens with the
  section collapsed and has no deep link; no app may highlight inside it (that would need code in another process,
  R5), and a notification is unreliable (Do Not Disturb hides it). Windows lists us as "Type3arabi" (the exe's
  FileDescription), one entry per exe path. The link under the icon's switch in Settings opens the same guide. Dragging it out of ^ works too.
  The ⁧ع⁩ / A indicator itself cannot stay: Windows shows only the active keyboard's indicator (ENG under English).
- Settings → Keyboard shortcuts → Switching: "Always show the Type3arabi icon in the notification area" (on by
  default).

## 7. Settings app (Tauri 2, bilingual; Arabic UI when Windows display language is Arabic)
| Page | Controls |
|---|---|
| General | Arabic⇄Latin toggle key (capture field); Global activation hotkey on/off + capture (shows conflicts: the companion writes `hotkey-status.txt`, "taken"/"invalid" appear under the field); start companion at sign-in; "Add" row when Type3arabi is not in this account's keyboards (per-machine install enabled it for the installing account only) |
| Typing | Latin keyboard layout (Auto/list); inline preview Arabic/Latin; article joining; Arabic punctuation; numerals Western/Eastern; predictive completions; candidates per page; Backspace re-edit; on focus loss keep preview/Latin; Latin in URL & e-mail fields |
| Typing shortcuts | (2026-12, Owner request) the user's **overrides only** — the engine's own table is never listed (docs/03 §6.7). Preset cards (switch, one-language description lines, example chips `typed ← result`; presets of one group switch each other off); an add form with a Letter/Word segmented control, "You type" (LTR) ← "You get" (RTL) fields, a one-line explanation of the kind, validation from the engine (the faulty field is outlined, reason in Arabic and English); the user's list (badge, Latin, ←, Arabic, delete); **Ideas** cards that fill the form (habits the engine cannot guess, and text typed often: `9 ← ق`, `c ← ك`, `mbrk ← مبروك`, an address). Saved with the other settings: a preset switch or a list change marks the form unsaved (Save glows, "Unsaved changes — press Save" stays in the footer) and is never dropped when the window regains focus. |
| Dialect | Auto (live bars of the detected mix) or fixed: ⁧شامي⁩ Levantine · ⁧مصري⁩ Egyptian · ⁧خليجي⁩ Gulf · ⁧عراقي⁩ Iraqi · ⁧مغربي⁩ Maghrebi · ⁧فصحى⁩ MSA |
| Diacritics & style | Allah form (4 radios with live preview); adverbial tanween on/off + style; hamza standard/relaxed; harakat from vowels light/full |
| My words | custom words table (Arabic, Latin spellings, dialect) with add/edit/delete; import/export CSV; learned choices (search, delete); **Export / Import learning** (`.t3learn`, optional settings; merge or replace; docs/03 §9.5); **Forget everything** |
| Appearance | theme; font family & size (with preview of the popup); footer hints; dialect badge |
| Apps | excluded apps (pick running exe); RTL assist on/off + window classes |
| Practice | a text box with 10 guided prompts ("type: sba7 el 5er") and live feedback |
| About | version, data version, licenses (NOTICE), privacy statement |
Settings writes `config.toml` atomically; changes apply on the next word in every app.

## 8. First run
Installer finish page: ☑ Open Type3arabi Settings (Practice page). The Practice page explains in 3 lines:
Win+Space (or the hotkey) to switch, type as you chat, Space to accept, Tab for harakat.

## 9. Accessibility
UIA provider per `docs/02 §9`; Narrator announces each highlighted candidate; high contrast honored; all
features reachable by keyboard; minimum text 11 DIP; hit targets ≥ 24×24.

## 10. Localization
UI strings in `apps/settings/src/i18n/{ar,en}.json` and `crates/t3a-ui/src/strings.rs` (Arabic + English;
popup uses Arabic labels, tooltips bilingual). Dialect names always shown in Arabic with English secondary.
