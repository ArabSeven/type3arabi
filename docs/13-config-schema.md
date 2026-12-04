# 13 — `config.toml` schema

Location: `%LOCALAPPDATA%\Type3arabi\config.toml`. Written only by the Settings app (atomic replace).
Read by the TIP (live reload, `docs/01 §6`) and `t3a-hotkey`. Unknown keys are ignored; invalid values fall
back to defaults with one error-log line. The canonical defaults file is `config/config.default.toml`
(tests assert the parser's defaults equal that file).

| Key | Type | Default | Meaning |
|---|---|---|---|
| `schema` | int | 1 | schema version |
| **[general]** | | | |
| `mode_toggle` | string | `"Ctrl+Space"` | `Ctrl+Space`, `Shift+Space`, `Ctrl+Shift+Space`, `ShiftTap`, `none` |
| `mode_scope` | string | `"global"` | `global` (one Arabic/Latin state everywhere) or `per_app` |
| `global_hotkey_enabled` | bool | `true` | register the global hotkey in `t3a-hotkey` |
| `global_hotkey` | string | `"Ctrl+Alt+A"` | modifiers `Ctrl`, `Alt`, `Shift`, `Win` + key name |
| **[typing]** | | | |
| `latin_layout` | string | `"auto"` | `auto` or KLID like `"0000040C"` |
| `inline_preview` | string | `"arabic"` | `arabic` or `latin` |
| `candidates_per_page` | int | 7 | 5–9 |
| `predictive_completions` | bool | `true` | |
| `article_joining` | bool | `true` | `docs/03 §6.4` |
| `reedit_backspace` | bool | `true` | `docs/02 §12.2` |
| `commit_on_focus_loss` | string | `"preview"` | `preview` or `latin` |
| `latin_in_url_email` | bool | `true` | `docs/02 §7` |
| **[dialect]** | | | |
| `profile` | string | `"auto"` | `auto`, `MSA`, `LEV`, `EGY`, `GLF`, `IRQ`, `MAG` |
| `seed_from_region` | bool | `true` | use Windows region for the auto prior |
| **[style]** | | | |
| `allah_form` | string | `"shadda"` | `plain`, `shadda`, `shadda_fatha`, `shadda_dagger` |
| `adverbial_tanween` | bool | `true` | |
| `tanween_style` | string | `"on_alif"` | `on_alif`, `before_alif`, `off` |
| `hamza` | string | `"standard"` | `standard`, `relaxed` |
| `vowel_harakat` | string | `"light"` | `light`, `full` |
| `arabic_punctuation` | bool | `true` | ⁧`، ؛ ؟`⁩ |
| `numerals` | string | `"western"` | `western`, `eastern` |
| **[learning]** | | | |
| `enabled` | bool | `true` | |
| `sticky_last_choice` | bool | `true` | |
| **[privacy]** | | | |
| `use_surrounding_text` | bool | `true` | read ≤ 64 chars before the caret for context (never stored) |
| `remove_stray_keyboards` | bool | `true` | `t3a-hotkey` checks every 5 minutes for Arabic keyboards Windows loaded that are not in the user's list (Arabic 101) and removes them from the session (`docs/02 §2` step 4); off = checks only in the first 3 minutes after sign-in |
| **[appearance]** | | | |
| `theme` | string | `"system"` | `system`, `light`, `dark` |
| `font_family` | string | `"Segoe UI"` | |
| `font_size` | int | 18 | DIPs, 14–28 |
| `footer_hints` | string | `"auto"` | `auto`, `always`, `never` |
| `show_dialect_badge` | bool | `true` | |
| `tray_icon` | bool | `true` | the ⁧ع⁩ / A mode icon in Windows' input indicator, with its quick-settings menu (docs/02 §10, docs/05 §6); "Hide this icon" in that menu sets it to `false` |
| `switch_icon` | bool | `true` | the companion's always-visible Type3arabi icon in the notification area: one click switches the app you were in to Type3arabi and back (docs/02 §11.1, docs/05 §6.2); "Hide this icon" in its menu sets it to `false` |
| **[apps]** | | | |
| `excluded` | array of string | `[]` | exe names where the TIP stays passive |
| `rtl_assist` | bool | `false` | `docs/02 §13` |
| `rtl_assist_classes` | array of string | `["Edit", "RichEdit20W", "RICHEDIT50W"]` | |
| **[keys]** | | | In-composition shortcuts. Chord = `Mod+…+Key`: modifiers `Ctrl`, `Alt`, `Shift`; key `Space`, `Enter`, `Tab`, `Backspace`, `a`–`z`, `0`–`9`; or `none` (unbound). A letter/digit needs Ctrl or Alt, Space/Enter/Backspace need a modifier, Esc is never allowed (they would break normal typing). Shortcuts Windows or common apps use (Ctrl+C/V/X/Z/A/S…, Alt+Tab, any Win combination; `reserved_shortcut`) are refused by Settings, and a reserved `general.global_hotkey` is not registered (status "reserved"). Invalid ⇒ default. The mode toggle is `general.mode_toggle`, the global hotkey `general.global_hotkey`. |
| `commit_latin` | string | `"Shift+Space"` | commit the typed Latin word as is, plus a space (no scrolling to the Latin row) |
| `open_tashkeel` | string | `"Tab"` | open the tashkeel editor on the highlighted candidate |
| `commit_harakat` | string | `"Ctrl+Enter"` | commit with harakat derived from the typed vowels |
| **[shortcuts]** | | | Custom typing shortcuts (docs/03 §6.7): the user's overrides only. Entries are `"latin=arabic"`; the Arabic side may not contain `"`, an ASCII `,` or `=` (use `،`). Invalid entries are skipped. Edited in Settings → Typing shortcuts. |
| `presets` | array of string | `[]` | built-in preset ids: `x-sheen`, `x-khaa`, `g-qaf`, `g-jeem`, `dh-dad`, `four-sheen`, `eight-ghain`, `apostrophe-ain`, `foreign-letters`, `greetings`, `blessings` (one per group: x, g) |
| `letters` | array of string | `[]` | letter shortcuts, e.g. `"x=خ"`: 1–4 Latin characters always read as 1–3 Arabic letters (replacing the engine's readings and a preset's) |
| `words` | array of string | `[]` | word shortcuts, e.g. `"ya5=يا أخي"`: a typed word whose text is offered first |

If a `[keys]` chord equals the mode toggle, the toggle wins. Every shortcut is editable in Settings →
Keyboard (M7) or by editing this file; the TIP re-reads it when a new composition starts.

`state.toml` (same folder, written by `t3a-hotkey`/TIP, read by Settings): `hotkey_conflict`, `last_error`, `data_version_seen`.
