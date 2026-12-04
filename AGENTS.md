# AGENTS.md — Type3arabi master governance

> This is the single source of authority for every agent (human or AI) working in this repository.
> If any other file disagrees with this one, this file wins. If `docs/` disagree with each other,
> the file with the lower number wins, and you record the conflict in `STATUS.md → Conflicts`.

---

## 0. What we are building (one paragraph)

**Type3arabi** is a Windows input method that lets people type Arabic by writing *Arabizi*
(Arabic chat alphabet: `mar7aba`, `3ala`, `2albi`, `sba7 el 5er`) on any Latin keyboard. It installs
as a real Windows keyboard under the Arabic language (one entry: **Arabic · Type3arabi**), works in every app
(Word, Chrome, WhatsApp Desktop, Teams, Notepad, Start search…), shows a Yamli/Maren-style RTL candidate
popup with the most likely Arabic word pre-selected, understands dialects (Levantine, Egyptian, Gulf,
Iraqi, Maghrebi, MSA), applies critical diacritics automatically (e.g. **⁧اللّه⁩**, **⁧شكراً⁩**), and lets the
user add any diacritic to any letter from inside the same popup. It is 100% offline, private,
and idle-cost-free. It is **free and open source**: code under **Apache-2.0**, the trained model
(`type3arabi.dat`) under **CC BY-NC-SA 4.0**, distributed only through GitHub Releases and the Microsoft Store
(ADR-0010).
**Brand names** (Owner, 2026-09-24): English **Type3arabi**, Arabic **⁧اكتب عربي⁩** — wherever the app, installer,
docs or website show an Arabic name. In running Arabic text write it as «⁧اكتب عربي⁩». The keyboard entry in the
Windows switcher stays "Arabic · Type3arabi".

## 1. Owner, roles, and how decisions work

| Role | Who | Authority |
|---|---|---|
| **Owner** | Hassan Obaida, the human who commissioned this repo | Final say on product, licensing, money (certificates, data purchases), and any change to a *Locked decision*. |
| **Architect docs** | `docs/` + `docs/adr/` | Encode the locked decisions. Agents implement them; they do not re-litigate them. |
| **Implementing agent** | You | Build exactly what the docs specify, milestone by milestone, and keep `STATUS.md` truthful. |

**Locked decisions** (changing any of these requires a new ADR in `docs/adr/` with status `Proposed`
and explicit Owner approval recorded in `STATUS.md → Owner decisions`):

1. Primary integration = **TSF Text Input Processor (TIP)** in-proc COM DLL, registered under **one** Arabic LANGID (ar-SA): users see a single "Arabic · Type3arabi" entry; dialects are never a user-visible choice. (ADR-0001, ADR-0009)
2. Implementation language = **Rust** (stable toolchain pinned in `rust-toolchain.toml`), `windows` crate **=0.62.2**. (ADR-0002)
3. Engine = **lexicon-constrained incremental beam search** with a log-linear model (transliteration model + dialect-mixture word LM + bigram context + user model), plus an unconstrained OOV path. No neural network in v1 runtime. (ADR-0003)
4. All runtime data = one **memory-mapped, read-only, zero-copy binary** `type3arabi.dat` shared by all processes. (ADR-0004)
5. **100% offline at runtime.** No network code in any shipped binary except the Settings app's optional "check for updates" (off by default, M7+). (ADR-0005)
6. Fallback "Overlay mode" (global keyboard hook) is **not built** unless Gate G1 fails (see `docs/09-roadmap.md`). (ADR-0006)
7. Settings app = **Tauri 2 (WebView2)**; it is the only component allowed to have a heavy UI stack. (ADR-0007)
8. Installer = **WiX Toolset MSI**, per-machine, x86 + x64 + ARM64 DLLs, registration through TSF APIs only. (ADR-0008)
9. **Free, open source, no servers**: code Apache-2.0; model CC BY-NC-SA 4.0 with full provenance in `DATASETS.md`;
   binaries only on GitHub Releases + Microsoft Store; static website on Cloudflare Pages; no ads, paid tiers,
   accounts or backend; donations optional and never tied to features. (ADR-0010)

When the docs are silent, follow the **Default rule**: choose the simplest option that keeps every
budget in `docs/06-performance-budget.md`, write it down in `STATUS.md → Agent decisions` (one line:
what, why), and continue. Never stop work to ask a question that has a documented default.

## 2. Read order (do this before your first change, every session)

1. `AGENTS.md` (this file) — rules.
2. `STATUS.md` — where the project is, current milestone, open questions.
3. `docs/09-roadmap.md` — the current milestone's scope and acceptance criteria.
4. The docs referenced by that milestone (each milestone lists them).
5. `docs/glossary.md` when a term is unclear.

Doc map:

| File | Contents |
|---|---|
| `docs/00-vision.md` | Product brief, principles, non-goals, target users |
| `docs/01-architecture.md` | Components, processes, data flow, repo layout, dependency policy |
| `docs/02-tsf-integration.md` | Exact TSF/COM design: interfaces, registration, key handling, composition, edge cases |
| `docs/03-engine-algorithm.md` | The prediction engine, precisely: model, search, scoring, dialects, learning, diacritics |
| `docs/04-data-pipeline.md` | Sources, licenses, build stages, training (EM), tuning, outputs |
| `docs/05-ux-spec.md` | Candidate popup, tashkeel editor, keys, mouse, RTL, themes, a11y, settings |
| `docs/06-performance-budget.md` | Hard latency / memory / size budgets and how they are measured |
| `docs/07-build-release.md` | Toolchain, CI, signing, installer, versioning, release checklist |
| `docs/08-testing-qa.md` | Test pyramid, eval gates, app-compat matrix, fuzzing, manual scripts |
| `docs/09-roadmap.md` | Milestones M0–M9 with scope, acceptance criteria, gates |
| `docs/10-risks.md` | Risk register with mitigations |
| `docs/11-overlay-fallback.md` | Plan B spec (only if Gate G1 fails) |
| `docs/12-binary-format.md` | `type3arabi.dat` byte layout |
| `docs/13-config-schema.md` | `config.toml` schema and defaults |
| `docs/research/prior-art.md` | Yamli, Maren, Google IME, ArabiziKit, academic results — what we take from each |
| `docs/adr/` | Architecture Decision Records |
| `data/sources.toml` | Every dataset: URL, license, allowed role, status |
| `DATASETS.md` | Public provenance of the model (generated from `data/sources.toml`) |
| `LICENSE`, `NOTICE.md` | Apache-2.0 (code); model license and attributions |

## 3. Hard rules (violating any of these is a release blocker)

### 3.1 Host-process safety (the TIP runs inside *other people's* apps)
- **R1. No panic may cross an FFI/COM boundary.** Every exported function and every COM method body
  is wrapped in `t3a_tip::guard(|| …)` which uses `std::panic::catch_unwind` and returns `E_FAIL` /
  `S_OK`-passthrough. Workspace profile uses `panic = "unwind"` — **never `abort`** (abort kills Word).
- **R2. After any caught panic the TIP enters *safe passthrough* for that process**: it eats no keys, shows
  no UI, and records one line (no user text) in the error log if writable.
- **R3. No blocking I/O, no allocation storms, no locks held across callbacks on the keystroke path.**
  The keystroke path is: `OnTestKeyDown → OnKeyDown → edit session → engine.push() → UI paint`.
  Allowed on that path: arithmetic, reads from the mmapped data, bounded `Vec` reuse (pre-allocated).
- **R4. No threads at activation.** At most one lazily-spawned background thread per process
  (the user-store writer), created on first commit that needs persistence.
- **R5. No global hooks, no DLL injection, no SetWindowsHookEx, no code patching** in the TIP.
- **R6. No registry writes except through TSF/COM registration APIs** in `DllRegisterServer`
  (`ITfInputProcessorProfileMgr::RegisterProfile`, `ITfCategoryMgr::RegisterCategory`) and standard
  COM `InprocServer32` keys. Never write the user's default-input-method registry directly.
- **R7. Respect app-container rules.** Never try to write files from an AppContainer process; never
  try to reach the network from the TIP. Detect AppContainer via token and degrade (no learning).

### 3.2 Privacy
- **R8. Never log, persist, or transmit typed text** except the user-learning store described in
  `docs/03 §9`, which stores (Latin key → chosen Arabic word) counts locally and can be wiped from Settings.
- **R9. Disable the engine** (pure Latin passthrough-by-commit, no learning) for input scopes
  `IS_PASSWORD`, `IS_PIN`… (full list in `docs/02 §7`). Disable **learning only** for `IS_PRIVATE`
  (incognito/InPrivate) and secure desktop (`TF_TMAE_SECUREMODE`).
- **R10. No telemetry.** No analytics, no crash upload. Ever. (Owner may revisit via ADR only.)

### 3.3 Dependencies & licensing
- **R11. Code dependencies** (anything linked into a shipped binary) must be Apache-2.0-compatible:
  MIT, Apache-2.0, BSD-2/3, ISC, Zlib, Unicode-3.0, Unlicense, CC0, MPL-2.0 (file-level). **Forbidden:** GPL,
  LGPL, AGPL, SSPL, any "non-commercial" or "research only" license. Enforced by `cargo deny check` in CI
  (`deny.toml`). Our own code is Apache-2.0 (`LICENSE`); new files need no per-file header.
- **R12. `t3a-engine` and `t3a-data` must have zero platform dependencies** and build/test on Linux.
  Allowed deps there: `bytemuck`, `memmap2` (loader only). Anything else needs an ADR.
- **R13. Every new dependency** gets one line in `docs/01-architecture.md §8 Dependency ledger`
  (crate, version, license, why, which binary). No line → PR rejected.
- **R14. Data** (ADR-0010). `data/sources.toml` is the only authority on what data may be used and how.
  - `approved`: may shape the shipped model for the listed `roles`. This requires a license compatible with the
    model's **CC BY-NC-SA 4.0**: CC0/public domain, MIT/BSD/Apache, ODC-By/PDDL, CC BY, CC BY-NC, CC BY-NC-SA,
    or written permission from the rights holder (kept privately in the gitignored `docs/evidence/licenses/`;
    the source's `notes` record who granted what, and when).
  - **Never in the model**: CC BY-SA, ODbL, NoDerivatives, research-only or custom terms, paid (LDC). These may be `eval-only`.
  - `provisional` (ADR-0011, Owner O14): license unstated but published openly for public use, clearance requested,
    and the Owner accepted using it in releases until the rights holder answers. `license_family = "unknown"`
    (model stays CC BY-NC-SA), `asked` + `notes` say when permission was requested; META lists it under
    `provisional_sources`, DATASETS.md in its own section. On a decline: `blocked`, rebuild with
    `--exclude-provisional`, ship the rebuilt model.
  - `internal`: license unstated, clearance requested. Only `--mode internal` builds may use it. Their `META` says
    `"distribution": "internal-only"` and lists the source ids. Public releases use `--mode release`
    (approved + provisional).
  - `eval-only` data never influences shipped weights, not even tuning (tuning uses `dev` splits of approved data).
    `blocked` sources are never downloaded. Unknown license ⇒ `internal` at most, unless the Owner makes it `provisional`.
  - Every approved source has `license_family` = `permissive` | `nc`, so `build-data --exclude-nc` can rebuild a
    model without NC data (the ADR-0010 exit path). `DATASETS.md` is regenerated from the registry
    (`uv run t3ap datasets-md`) whenever it changes.
  - Nothing downloaded or derived from third-party data is committed to git. Releases carry the model.

### 3.4 Code quality
- **R15.** `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and
  `cargo test --workspace` pass before every commit. Windows-only crates are checked in the Windows CI job.
- **R16.** `unsafe` only in `t3a-tip`, `t3a-ui`, `t3a-hotkey`, `t3a-paths`, the mmap loader in `t3a-data`, and the
  C-ABI buffer handoff in `t3a-wasm` (the website's in-browser engine).
  Every `unsafe` block carries a `// SAFETY:` comment.
- **R17.** Public items in `t3a-engine` are documented; every algorithmic constant lives in
  `EngineParams` (loaded from the data file's `PARM` section) — no magic numbers in search code.
- **R18.** Every bug fix adds a regression test (unit test, eval row in `data/eval/regressions.tsv`,
  or app-compat script entry).
- **R19.** Arabic strings in code/tests are written as literal Arabic in UTF-8 **plus** a comment with
  the code points when marks are involved (marks are invisible in many editors):
  `"اللّه" // U+0627 U+0644 U+0644 U+0651 U+0647`.

## 4. Working protocol

1. **One milestone at a time.** Only work on tasks inside the current milestone (`STATUS.md`).
   Items discovered for later go to `STATUS.md → Backlog` with the milestone they belong to.
2. **Small vertical commits.** Conventional commits: `feat(engine): …`, `fix(tip): …`, `docs: …`,
   `data: …`, `test: …`, `build: …`. One logical change per commit.
3. **Update `STATUS.md` at the end of every session**: done, in progress, next, blockers,
   measured numbers (accuracy, latency) with the command that produced them.
4. **Acceptance = evidence.** A milestone is done only when every acceptance criterion in
   `docs/09-roadmap.md` has evidence recorded in `STATUS.md` (command output, eval report path,
   screenshot path under `docs/evidence/`).
5. **Spikes are time-boxed** (budget stated in the roadmap). A spike ends with a short write-up in
   `docs/spikes/Sx-name.md`: question, what was tried, answer, decision taken.
6. **Questions for the Owner** go to `STATUS.md → Owner questions` with the default you are
   applying meanwhile. Continue with the default.
7. **Never edit locked sections of docs silently.** To propose a change, add an ADR (`Proposed`) and
   an Owner question.

## 5. Definition of Done (per task)

- [ ] Behavior matches the spec section it implements (cite it in the commit body: `Spec: docs/03 §5.2`).
- [ ] Tests added/updated; `cargo test --workspace` green; Windows job green if Windows code changed.
- [ ] `t3a-tip` / `t3a-ui` changed ⇒ `tsf_harness` passes on x64 **and** x86 (§7).
- [ ] Never record a gate or "works in app X" as passed without evidence someone actually ran (harness output,
      Owner report, screenshot). Unverified is written as unverified.
- [ ] Budgets in `docs/06` still met (bench/eval numbers pasted into `STATUS.md` if the task touches the hot path or data).
- [ ] No new dependency without ledger entry; `cargo deny check` green.
- [ ] Docs updated if behavior visible to users or other components changed.

## 6. Repository layout (authoritative)

```
AGENTS.md                 ← this file
STATUS.md                 ← living progress log (agents update)
README.md                 ← human overview
LICENSE                   ← Apache-2.0 (code)
NOTICE.md                 ← attributions (code deps + data); model license
DATASETS.md               ← model provenance (generated)
Cargo.toml                ← workspace
rust-toolchain.toml
deny.toml                 ← license/advisory policy
config/config.default.toml
crates/
  t3a-engine/             ← pure Rust prediction engine (no Windows deps)
  t3a-data/               ← binary format: writer (builder) + zero-copy reader
  t3a-cli/                ← dev REPL, eval harness, benchmark, data builder CLI
  t3a-tip/                ← TSF TIP cdylib (Windows only)
  t3a-ui/                 ← candidate popup + tashkeel editor (Windows only, Direct2D/DirectWrite)
  t3a-hotkey/             ← optional tiny companion for the global activation hotkey (Windows only)
  t3a-paths/              ← shared Windows helpers: known folders, user dir + AppContainer ACL, error log
  t3a-wasm/               ← the engine as WebAssembly for the website playground (C ABI, JSON out; no deps)
apps/settings/            ← Tauri 2 settings app (created in M7)
installer/                ← WiX MSI project (created in M7)
tools/pipeline/           ← Python (uv) data pipeline: fetch, count, align, tune
data/
  sources.toml            ← dataset registry + licenses
  seed/                   ← hand-authored rules and tables (source of truth, reviewed by humans)
  eval/                   ← evaluation sets (smoke, regressions); large sets are fetched, not committed
docs/                     ← architecture & specs (see §2)
.github/workflows/        ← CI
```

## 7. Commands

```bash
cargo test --workspace                          # all portable tests (Linux/Windows)
cargo run -p t3a-cli -- repl --dialect LEV      # type Arabizi, see ranked candidates (seed-only until M3)
cargo run -p t3a-cli -- eval data/eval/smoke.tsv --misses   # accuracy report (top-1, hit@5, MRR per dialect)
cargo run -p t3a-cli -- explain 3allam --dialect MSA       # alignment + harakat-from-vowels for each candidate
cargo run -p t3a-cli -- bench                   # per-keystroke latency percentiles
cargo run -p t3a-cli -- build-data --out target/type3arabi.dat   # (M2+) compile pipeline outputs
cargo deny check
cd tools/pipeline && uv run pytest && uv run t3ap sources        # pipeline tests + dataset registry
cd tools/pipeline && uv run t3ap bidi           # BiDi-format mixed Arabic/English docs + release notes (CLAUDE.md)
# Local note: if rustup cannot download the pinned toolchain, RUSTUP_TOOLCHAIN=stable uses your installed one.
# Windows only:
cargo run --release -p t3a-tip --example tsf_harness --target x86_64-pc-windows-msvc   # TIP in a real TSF host, no install
cargo run --release -p t3a-tip --example tsf_harness --target i686-pc-windows-msvc
cargo run --release -p t3a-tip --example imm32_harness --target x86_64-pc-windows-msvc   # TIP behind CUAS in an IMM32 app (Avalonia-like); real keys; needs a registered profile; build the lib first
powershell -ExecutionPolicy Bypass -File .\scripts\dev-install.ps1     # build, copy to Program Files, one Arabic profile
powershell -ExecutionPolicy Bypass -File .\scripts\dev-uninstall.ps1   # remove (also repairs older broken installs)
# Never regsvr32 a DLL inside target\: Windows keeps registered DLLs loaded (locked) in every app.
```

## 8. Glossary (minimum)

- **Arabizi** — Arabic written with Latin letters + digits (`3`=⁧ع⁩‎, `7`=⁧ح⁩‎, `2`=⁧ء⁩‎/⁧ق⁩‎, `5`=⁧خ⁩‎, `9`=⁧ص⁩‎/⁧ق⁩‎ …).
- **TIP** — TSF Text Input Processor: the COM DLL Windows loads into apps to provide an input method.
- **Composition** — the underlined, not-yet-committed text inside the app while the user types a word.
- **Candidate** — one Arabic option in the popup; **default candidate** = row 1, committed by Space.
- **Latin buffer** — the Arabizi characters typed for the current word.
- **Tashkeel / harakat** — Arabic diacritics: fatha َ, damma ُ, kasra ِ, sukun ْ, shadda ّ, tanween ً ٌ ٍ, dagger alif ٰ.
- **Dialect group** — one of `MSA, LEV, EGY, GLF, IRQ, MAG` (see `docs/03 §7`).
Full glossary: `docs/glossary.md`.
