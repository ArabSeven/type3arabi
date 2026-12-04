// Type3arabi Settings UI. All reads/writes go through the Rust commands (src/main.rs).
const invoke = (cmd, args) => window.__TAURI__.core.invoke(cmd, args);
const $ = (s) => document.querySelector(s);
const $$ = (s) => [...document.querySelectorAll(s)];

let current = null;
/** The settings as last loaded from or saved to config.toml: the form has unsaved edits when it differs. */
let savedJson = "";
const isDirty = () => current !== null && JSON.stringify(collect()) !== savedJson;
/** Show that edits wait for Save (a preset switch or a list change applies only once saved). */
function markDirty() {
  const dirty = isDirty();
  $("#save").classList.toggle("dirty", dirty);
  if (dirty) status("تغييرات غير محفوظة — اضغط حفظ لتطبيقها", "Unsaved changes — press Save to apply them", "warn");
  else if ($("#status").className === "warn") status("");
}
/** Fill the form from config.toml (not from defaults): this is the saved state. */
function fillSaved(s) {
  fill(s);
  savedJson = JSON.stringify(collect());
  $("#save").classList.remove("dirty");
}

// ---- navigation
function showPage(id) {
  const b = $(`nav button[data-page="${id}"]`);
  if (!b && !$(`section.page#${id}`)) return;
  // A page without a nav entry (the icon guide) leaves no nav button highlighted.
  $$("nav button").forEach((x) => x.classList.toggle("active", x === b));
  $$(".page").forEach((p) => p.classList.toggle("active", p.id === id));
  if (id === "icon") watchIcon();
}

// ---- the icon guide: says "done" once Windows keeps the icon visible (read-only check)
let iconTimer = 0;
async function refreshIconState() {
  const el = $("#icon-state");
  let v = null;
  try { v = await invoke("switch_icon_visible"); } catch { v = null; }
  el.textContent = "";
  el.className = `icon-state ${v === true ? "ok" : "wait"}`;
  const [ar, en] = v === true
    ? ["✓ تم — الأيقونة ظاهرة دائماً في شريط المهام.", "Done: the icon is always visible on the taskbar."]
    : ["بانتظار الخطوة 3 … (تتحدّث هذه الرسالة وحدها)", "Waiting for step 3… (this line updates by itself)"];
  el.append(Object.assign(document.createElement("span"), { textContent: ar }),
    Object.assign(document.createElement("span"), { textContent: en, lang: "en" }));
  if (v === true) { clearInterval(iconTimer); iconTimer = 0; }
}
function watchIcon() {
  refreshIconState();
  if (!iconTimer) iconTimer = setInterval(() => {
    if (!$("#icon").classList.contains("active")) { clearInterval(iconTimer); iconTimer = 0; return; }
    refreshIconState();
  }, 1500);
}
$$("nav button[data-page]").forEach((b) => b.addEventListener("click", () => showPage(b.dataset.page)));
document.addEventListener("click", (e) => {
  const g = e.target.closest("[data-goto]");
  if (!g) return;
  e.preventDefault();
  showPage(g.dataset.goto);
});

// ---- binding between the Settings object and the form
function fill(s) {
  current = { ...s };
  for (const k of ["shortcut_presets", "shortcut_letters", "shortcut_words"]) current[k] = [...(s[k] || [])];
  renderShortcuts();
  $$("[data-key]").forEach((el) => {
    const v = s[el.dataset.key];
    if (el.type === "checkbox") el.checked = !!v;
    else el.value = v;
    el.classList.remove("invalid");
  });
  $$('[data-kind="hotkey"]').forEach((el) => (el.disabled = !s.global_hotkey_enabled));
}

function collect() {
  const s = { ...current };
  for (const k of ["shortcut_presets", "shortcut_letters", "shortcut_words"]) s[k] = [...current[k]];
  $$("[data-key]").forEach((el) => {
    const k = el.dataset.key;
    if (el.type === "checkbox") s[k] = el.checked;
    else if (el.type === "number") s[k] = parseInt(el.value, 10);
    else s[k] = el.value;
  });
  return s;
}

/** Footer message: an Arabic line and an English line (each its own bidi run), optionally a path shown
 *  once. Success and info fade after 5 s; errors stay until the next action (they say what to do). */
let statusTimer = 0;
function status(ar, en, kind, path) {
  const el = $("#status");
  clearTimeout(statusTimer);
  el.textContent = "";
  el.className = kind || "";
  if (ar) el.append(Object.assign(document.createElement("span"), { textContent: ar }));
  if (en) el.append(Object.assign(document.createElement("span"), { textContent: en, lang: "en" }));
  if (path) el.append(Object.assign(document.createElement("span"), { textContent: path, className: "path" }));
  if ((ar || en) && kind !== "err" && kind !== "warn") {
    statusTimer = setTimeout(() => {
      el.classList.add("is-fading");
      statusTimer = setTimeout(() => { el.textContent = ""; el.className = ""; }, 300);
    }, 5000);
  }
}

// ---- shortcut capture
// Click a field → it waits for a shortcut. Esc (or clicking elsewhere) cancels and keeps the old
// value. An invalid or unsupported shortcut is explained and never stored: the field keeps waiting,
// so the next attempt works and Save is never blocked by a rejected attempt.
const KEY_NAMES = { " ": "Space", Enter: "Enter", Tab: "Tab", Backspace: "Backspace" };
const MODIFIERS = ["Control", "Alt", "Shift", "Meta", "AltGraph", "OS"];
const WAITING = "…اضغط الاختصار (Esc للإلغاء) / press keys (Esc cancels)";

function chordFromEvent(e, kind) {
  if (MODIFIERS.includes(e.key)) return null;
  let key = KEY_NAMES[e.key];
  if (!key && /^[a-z0-9]$/i.test(e.key)) key = e.key.toUpperCase();
  if (!key && kind === "hotkey" && /^F([1-9]|1[0-9]|2[0-4])$/.test(e.key)) key = e.key;
  if (!key) return undefined;
  const mods = [];
  if (e.ctrlKey) mods.push("Ctrl");
  if (e.altKey) mods.push("Alt");
  if (e.shiftKey) mods.push("Shift");
  if (e.metaKey && kind === "hotkey") mods.push("Win");
  return [...mods, key].join("+");
}

function stopCapture(el, value) {
  el.classList.remove("capturing");
  el.value = value;
  delete el.dataset.capturing;
  el.blur();
  markDirty();
}
document.addEventListener("change", (e) => { if (e.target.closest?.("[data-key]")) markDirty(); });

$$('input[data-kind]').forEach((el) => {
  el.addEventListener("focus", () => {
    if (el.dataset.capturing) return;
    el.dataset.capturing = "1";
    el.dataset.before = el.value;
    el.classList.add("capturing");
    el.classList.remove("invalid");
    el.value = WAITING;
  });
  el.addEventListener("blur", () => {
    if (el.dataset.capturing) {
      el.classList.remove("capturing");
      el.value = el.dataset.before;
      delete el.dataset.capturing;
      // Shortcuts Windows handles itself (Win+Shift+S, Alt+Tab…) never reach this window: it just
      // loses the focus. Say so instead of failing silently.
      if (!document.hasFocus()) {
        status("يبدو أن ويندوز استخدم هذا الاختصار (خرجت النافذة من التركيز) — اختر اختصاراً آخر.\u200F", "Windows seems to have used that shortcut (this window lost the focus) — choose another one.", "err");
      }
    }
  });
  el.addEventListener("keydown", async (e) => {
    e.preventDefault();
    e.stopPropagation();
    if (!el.dataset.capturing || el.dataset.checking) return;
    if (e.key === "Escape" && !e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey) {
      stopCapture(el, el.dataset.before);
      status("");
      return;
    }
    const chord = chordFromEvent(e, el.dataset.kind);
    if (chord === null) return; // a modifier on its own: keep waiting for the key
    if (chord === undefined) {
      status("هذا المفتاح غير مدعوم — جرّب غيره أو اضغط Esc", "That key is not supported — try another, or press Esc", "err");
      return;
    }
    el.dataset.checking = "1";
    let problem = null; // [ar, en] reason, or null when the shortcut can be used
    try {
      problem = await invoke("check_shortcut", { chord, kind: el.dataset.kind });
    } catch {
      problem = ["تعذّر التحقّق من الاختصار", "the shortcut could not be checked"];
    } finally {
      delete el.dataset.checking;
    }
    const ok = !problem;
    if (!el.dataset.capturing) return; // cancelled while checking
    const same = (v) => (v || "").toLowerCase() === chord.toLowerCase();
    const clash =
      el.dataset.kind === "chord" &&
      ($$('input[data-kind="chord"]').some((o) => o !== el && same(o.value)) ||
        same($('[data-key="mode_toggle"]')?.value));
    if (!ok || clash) {
      const [whyAr, whyEn] = clash
        ? ["مستخدم لإجراء آخر في «اكتب عربي»", "it is already used by another Type3arabi shortcut"]
        : problem;
      status(`لا يمكن استخدام «${chord}»: ${whyAr}. جرّب اختصاراً آخر أو Esc للإلغاء.\u200F`, `"${chord}" can't be used: ${whyEn}. Try another, or press Esc.`, "err");
      return; // keep waiting; nothing is stored
    }
    stopCapture(el, chord);
    status("");
  });
});

$$("button.none").forEach((b) =>
  b.addEventListener("click", () => {
    const input = b.parentElement.querySelector("input");
    input.value = "none";
    input.classList.remove("invalid");
    markDirty();
  })
);

$('[data-key="global_hotkey_enabled"]').addEventListener("change", (e) => {
  $('[data-kind="hotkey"]').disabled = !e.target.checked;
});

// ---- typing shortcuts (docs/03 §6.7): presets, the user's own entries, ideas
let presets = [];
let scKind = "letter";
const SC_HELP = {
  letter: ["تُقرأ هذه الأحرف اللاتينية دائماً هكذا، في أي كلمة، بدلاً من قراءات «اكتب عربي» المعتادة.",
    "These Latin letters are always read this way, inside any word, instead of Type3arabi's usual readings."],
  word: ["عندما تكتب هذه الكلمة وحدها يظهر نصّك أولاً. تبقى الاقتراحات الأخرى في القائمة.",
    "When you type this word on its own, your text comes first. The other suggestions stay in the list."],
};
// Ideas, not the engine's table: habits the engine cannot guess, and text you type often.
const IDEAS = [
  { kind: "letter", latin: "9", arabic: "ق", ar: "الرقم 9 عندك دائماً ق", en: "Your 9 always means ق" },
  { kind: "letter", latin: "c", arabic: "ك", ar: "تكتب c بدل k", en: "You write c for k (French habit)" },
  { kind: "word", latin: "mbrk", arabic: "مبروك", ar: "كلمة تكتبها كثيراً، باختصارك", en: "A word you type often, your way" },
  { kind: "word", latin: "yslmo", arabic: "يسلمو إيديك", ar: "عبارة كاملة بكلمة واحدة", en: "A whole phrase from one word" },
  { kind: "word", latin: "jessy", arabic: "جيسي", ar: "اسم بالتهجئة التي تريدها", en: "A name, spelled the way you want" },
  { kind: "word", latin: "addr", arabic: "شارع الملك فهد، الرياض", ar: "عنوانك أو توقيعك كاملاً", en: "Your address or sign-off, in full" },
];

const el = (tag, props = {}, ...kids) => {
  const e = Object.assign(document.createElement(tag), props);
  e.append(...kids);
  return e;
};

function setScKind(kind) {
  scKind = kind;
  $$("[data-sc-kind]").forEach((b) => b.setAttribute("aria-checked", String(b.dataset.scKind === kind)));
  $("#sc-help-ar").textContent = SC_HELP[kind][0];
  $("#sc-help-en").textContent = SC_HELP[kind][1];
  $("#sc-latin").placeholder = kind === "letter" ? "x" : "sbkh";
  $("#sc-arabic").placeholder = kind === "letter" ? "خ" : "صباح الخير";
}
$$("[data-sc-kind]").forEach((b) => b.addEventListener("click", () => setScKind(b.dataset.scKind)));

function renderPresets() {
  const box = $("#presets");
  box.textContent = "";
  for (const p of presets) {
    const on = current?.shortcut_presets.includes(p.id);
    const input = el("input", { type: "checkbox", checked: !!on });
    input.dataset.preset = p.id;
    input.addEventListener("change", () => {
      let list = current.shortcut_presets.filter((id) => id !== p.id);
      if (input.checked) {
        // One preset per letter: switching x = خ on switches x = ش off.
        const sameGroup = presets.filter((q) => q.group === p.group).map((q) => q.id);
        list = list.filter((id) => !sameGroup.includes(id));
        list.push(p.id);
      }
      current.shortcut_presets = list;
      renderPresets();
      markDirty();
    });
    // Examples are chips of their own (typed ← result), so Arabic and Latin never share a bidi run.
    const examples = el("span", { className: "examples" },
      ...(p.examples || []).map(([typed, result]) =>
        el("span", { className: "ex" }, el("code", { textContent: typed, lang: "en" }), el("i", { textContent: "←" }),
          el("b", { textContent: result, lang: "ar" }))));
    const card = el("label", { className: `preset${on ? " on" : ""}` },
      el("span", { className: "preset__text" },
        el("b", { className: "preset__name", textContent: p.name_ar }),
        el("small", { textContent: p.about_ar, lang: "ar" }),
        el("small", { textContent: p.about_en, lang: "en" }),
        examples),
      input);
    card.setAttribute("role", "listitem");
    box.append(card);
  }
}

function renderList() {
  const box = $("#sc-list");
  box.textContent = "";
  const rows = [
    ...current.shortcut_letters.map((e) => ["letter", e]),
    ...current.shortcut_words.map((e) => ["word", e]),
  ];
  for (const [kind, entry] of rows) {
    const i = entry.indexOf("=");
    const latin = entry.slice(0, i), arabic = entry.slice(i + 1);
    const del = el("button", { className: "secondary del", type: "button", title: "حذف / Delete" }, "×");
    del.setAttribute("aria-label", `Delete ${latin}`);
    del.addEventListener("click", () => {
      const k = kind === "letter" ? "shortcut_letters" : "shortcut_words";
      current[k] = current[k].filter((x) => x !== entry);
      renderList();
      markDirty();
    });
    const row = el("div", { className: `sc-row ${kind}` },
      el("span", { className: "badge", textContent: kind === "letter" ? "حرف · Letter" : "كلمة · Word" }),
      el("code", { className: "latin", textContent: latin, lang: "en" }),
      el("span", { className: "arrow", textContent: "←" }),
      el("span", { className: "arabic", textContent: arabic, lang: "ar" }),
      del);
    row.setAttribute("role", "listitem");
    box.append(row);
  }
}

function renderIdeas() {
  const box = $("#ideas");
  box.textContent = "";
  for (const idea of IDEAS) {
    const b = el("button", { className: "idea", type: "button" },
      el("span", { className: "idea__pair" },
        el("code", { textContent: idea.latin, lang: "en" }), " ← ", el("b", { textContent: idea.arabic, lang: "ar" })),
      el("small", { textContent: idea.ar, lang: "ar" }),
      el("small", { textContent: idea.en, lang: "en" }));
    b.addEventListener("click", () => {
      setScKind(idea.kind);
      $$("#sc-latin, #sc-arabic").forEach((i) => i.classList.remove("invalid"));
      $("#sc-latin").value = idea.latin;
      $("#sc-arabic").value = idea.arabic;
      $("#sc-arabic").focus();
      status("عدّل الاقتراح إن أردت ثم اضغط إضافة", "Adjust it if you like, then press Add");
    });
    box.append(b);
  }
}

function renderShortcuts() {
  if (!current) return;
  renderPresets();
  renderList();
}

async function addShortcut() {
  const latinEl = $("#sc-latin"), arabicEl = $("#sc-arabic");
  const latin = latinEl.value.trim(), arabic = arabicEl.value.trim();
  latinEl.classList.remove("invalid");
  arabicEl.classList.remove("invalid");
  let problem = null;
  try {
    problem = await invoke("check_typing_shortcut", { kind: scKind, latin, arabic });
  } catch {
    problem = ["تعذّر التحقّق من الاختصار", "the shortcut could not be checked", "latin"];
  }
  if (problem) {
    (problem[2] === "arabic" ? arabicEl : latinEl).classList.add("invalid");
    status(`${problem[0]}\u200F`, problem[1], "err");
    return;
  }
  const k = scKind === "letter" ? "shortcut_letters" : "shortcut_words";
  const entry = `${latin}=${arabic}`;
  const sameLatin = (x) => x.slice(0, x.indexOf("=")).toLowerCase() === latin.toLowerCase();
  if (current[k].includes(entry)) {
    status("هذا الاختصار موجود", "That shortcut is already in your list", "err");
    return;
  }
  const also = current[k].some(sameLatin);
  current[k] = [...current[k], entry];
  latinEl.value = "";
  arabicEl.value = "";
  renderList();
  status(also ? "أُضيف كخيار آخر لنفس الأحرف — اضغط حفظ لتطبيقه" : "أُضيف — اضغط حفظ لتطبيقه",
    also ? "Added as another choice for the same letters — press Save to apply" : "Added — press Save to apply", "warn");
  $("#save").classList.add("dirty");
  latinEl.focus();
}
$("#sc-add").addEventListener("click", addShortcut);
["#sc-latin", "#sc-arabic"].forEach((s) => {
  $(s).addEventListener("keydown", (e) => { if (e.key === "Enter") { e.preventDefault(); addShortcut(); } });
  $(s).addEventListener("input", () => $(s).classList.remove("invalid"));
});
setScKind("letter");
renderIdeas();

// ---- actions
$("#save").addEventListener("click", async () => {
  try {
    await invoke("save_settings", { settings: collect() });
    current = collect();
    savedJson = JSON.stringify(current);
    $("#save").classList.remove("dirty");
    status("تم الحفظ — يطبَّق عند الكلمة التالية", "Saved — applies from the next word", "ok");
    // The companion re-registers the hotkey on save; show a conflict once it has answered.
    setTimeout(refreshKeyboard, 700);
  } catch (errors) {
    status("", (Array.isArray(errors) ? errors : [String(errors)]).join("\n"), "err");
  }
});

$("#reset").addEventListener("click", async () => {
  fill(await invoke("defaults"));
  $("#save").classList.toggle("dirty", isDirty());
  status("القيم الافتراضية — اضغط حفظ لتطبيقها", "Defaults loaded — press Save to apply");
});

$("#wipe").addEventListener("click", async () => {
  if (!confirm("نسيان كل الكلمات والاختيارات المتعلَّمة؟\u200F\nForget every learned word and choice?")) return;
  try {
    await invoke("wipe_learning");
    status("تم نسيان كل ما تعلّمه «اكتب عربي»", "Everything learned was forgotten", "ok");
  } catch (e) {
    status("", String(e), "err");
  }
});

// ---- move learning to another PC (export / import a .t3learn file)
$("#export").addEventListener("click", async () => {
  try {
    const r = await invoke("export_learning", { includeSettings: $("#export-settings").checked });
    status(`تم التصدير: ${r.records} اختياراً`, `Exported ${r.records} choices`, "ok", r.path);
    renderHistory();
  } catch (e) {
    status("", String(e), "err");
  }
});

let importBytes = null;
let importName = "";
$("#import").addEventListener("click", () => $("#import-file").click());
$("#import-file").addEventListener("change", async (e) => {
  const file = e.target.files[0];
  e.target.value = "";
  if (!file) return;
  try {
    importBytes = Array.from(new Uint8Array(await file.arrayBuffer()));
    importName = file.name;
    const p = await invoke("inspect_learning", { bytes: importBytes });
    const sum = $("#import-summary");
    sum.textContent = "";
    sum.append(Object.assign(document.createElement("span"), { textContent: `«${file.name}»: ${p.records} اختياراً متعلَّماً${p.has_settings ? " + إعدادات" : ""}` }),
      Object.assign(document.createElement("span"), { textContent: `${p.records} learned choices${p.has_settings ? " + settings" : ""}`, lang: "en" }));
    $("#import-settings-row").hidden = !p.has_settings;
    $("#import-settings").checked = false;
    $("#import-panel").hidden = false;
    status("");
  } catch (err) {
    importBytes = null;
    status("لا يمكن قراءة الملف", String(err), "err");
  }
});
$("#import-cancel").addEventListener("click", () => { importBytes = null; $("#import-panel").hidden = true; });
$("#import-go").addEventListener("click", async () => {
  if (!importBytes) return;
  const replace = document.querySelector('input[name="import-mode"]:checked').value === "replace";
  if (replace && !confirm("استبدال كل ما تعلّمه هذا الجهاز بمحتوى الملف؟\u200F\nReplace everything this PC learned with the file?")) return;
  try {
    const r = await invoke("import_learning", { bytes: importBytes, replace, restoreSettings: $("#import-settings").checked, fileName: importName });
    importBytes = null;
    $("#import-panel").hidden = true;
    if (r.settings_restored) fillSaved(await invoke("get_settings"));
    status(`تم استيراد ${r.records} اختياراً${r.settings_restored ? " والإعدادات" : ""} — يطبَّق في كل البرامج من الكلمة التالية`,
      `Imported ${r.records} choices${r.settings_restored ? " and settings" : ""} — every app uses them from the next word`, "ok");
    renderHistory();
  } catch (err) {
    status("", String(err), "err");
  }
});

// ---- transfer history (newest first; local time)
const pad = (n) => String(n).padStart(2, "0");
const when = (t) => {
  const d = new Date(t * 1000);
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
};
async function renderHistory() {
  const box = $("#history");
  let items = [];
  try { items = await invoke("transfer_history"); } catch { /* history is a convenience */ }
  box.textContent = "";
  for (const h of items) {
    const exp = h.kind === "export";
    const row = Object.assign(document.createElement("div"), { className: `hrow ${h.kind}` });
    row.setAttribute("role", "listitem");
    const ic = Object.assign(document.createElement("span"), { className: "ic", textContent: exp ? "↑" : "↓" });
    ic.setAttribute("aria-hidden", "true");
    const extra = exp ? (h.settings ? " + الإعدادات" : "") : `${h.mode === "replace" ? " · استبدال" : " · دمج"}${h.settings ? " + الإعدادات" : ""}`;
    const extraEn = exp ? (h.settings ? " + settings" : "") : `${h.mode === "replace" ? " · replaced" : " · merged"}${h.settings ? " + settings" : ""}`;
    const what = Object.assign(document.createElement("span"), { className: "what" });
    what.append(`${exp ? "تصدير" : "استيراد"} ${h.records} اختياراً${extra}`,
      Object.assign(document.createElement("small"), { textContent: `${exp ? "Export" : "Import"} · ${h.records} choices${extraEn}` }));
    const time = Object.assign(document.createElement("time"), { textContent: when(h.t), dateTime: new Date(h.t * 1000).toISOString() });
    const file = Object.assign(document.createElement("span"), { className: "file", textContent: h.file });
    row.append(ic, what, time, file);
    box.append(row);
  }
}

// ---- links open in the default browser (only the few pages the Rust side allows)
document.addEventListener("click", (e) => {
  const a = e.target.closest("[data-link]");
  if (!a) return;
  e.preventDefault();
  invoke("open_url", { url: a.dataset.link }).catch(() => {});
});

// ---- this user's keyboard + hotkey registration (docs/05 §7)
async function refreshKeyboard() {
  let k;
  try { k = await invoke("keyboard_status"); } catch { return; }
  $("#keyboard-row").hidden = k.enabled;
  const note = $("#hotkey-state");
  const msg = {
    taken: ["هذا الاختصار مستخدم من برنامج آخر — اختر اختصاراً غيره", "This shortcut is used by another program — choose another one"],
    invalid: ["الاختصار المحفوظ غير صالح — اختر اختصاراً جديداً", "The saved shortcut is not valid — choose a new one"],
    reserved: ["الاختصار المحفوظ يستخدمه ويندوز أو البرامج، فلم يُفعَّل — اختر اختصاراً آخر", "The saved shortcut is used by Windows or common apps, so it is not active — choose another one"],
  }[k.hotkey_state];
  note.hidden = !msg || !current?.global_hotkey_enabled;
  if (msg) note.textContent = `${msg[0]}\u200F · ${msg[1]}`;
}
$("#add-keyboard").addEventListener("click", async () => {
  try {
    await invoke("add_keyboard");
    status("تمت إضافة «اكتب عربي» إلى لوحات المفاتيح — اضغط Win+Space", "Type3arabi was added to your keyboards — press Win+Space", "ok");
  } catch (e) {
    status("", String(e), "err");
  }
  refreshKeyboard();
});
// Settings changed elsewhere (the tray menu writes config.toml too): show them when this window comes
// back, unless the form has unsaved edits.
async function refreshSettings() {
  // Never replace edits the user has not saved yet (they were lost here before, 2026-12-04).
  if (!current || isDirty()) return;
  let s;
  try { s = await invoke("get_settings"); } catch { return; }
  if (JSON.stringify(s) !== JSON.stringify(current)) fillSaved(s);
}
window.addEventListener("focus", () => { refreshKeyboard(); refreshSettings(); });

// ---- startup
(async () => {
  renderHistory();
  try { presets = await invoke("shortcut_presets"); } catch { presets = []; }
  fillSaved(await invoke("get_settings"));
  try { const page = await invoke("initial_page"); if (page) showPage(page); } catch { /* first page */ }
  refreshKeyboard();
  const a = await invoke("about");
  $("#about-info").innerHTML = "";
  for (const [k, v] of [["الإصدار / Version", a.version], ["الإعدادات / Settings file", a.config_path], ["البيانات / Data", a.data_file]]) {
    const dt = document.createElement("dt");
    dt.textContent = k;
    const dd = document.createElement("dd");
    dd.textContent = v;
    $("#about-info").append(dt, dd);
  }
})();
