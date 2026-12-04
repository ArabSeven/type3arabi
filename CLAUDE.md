@AGENTS.md

# Project rules for Claude (in addition to AGENTS.md)

## BiDi: mixed Arabic/English text (Owner, 2026-12-04) — permanent

Every Type3arabi release note and every document (Markdown in the repository, the Settings window's HTML) that
mixes Arabic and English text is BiDi-formatted, now and in the future:

1. **Base direction per paragraph.** Each paragraph, list item, heading, quote and table cell gets the direction
   of the language it is written in. A right-to-left paragraph in Markdown is wrapped in `<div dir="rtl">` (with blank
   lines around its content); a right-to-left list item, heading, quote or table cell is wrapped in RLI (U+2067) …
   PDI (U+2069), because Markdown cannot give those their own `dir`.
2. **Isolate the other direction.** Arabic inside English is wrapped in RLI … PDI, Latin (words, keys, versions,
   file names) inside Arabic in LRI (U+2066) … PDI. Use FSI (U+2068) only when the direction is unknown, and LRM (U+200E) /
   RLM (U+200F) where a single mark is enough. Existing marks are kept. This keeps punctuation, parentheses,
   numbers and version strings (`1.1.5`, `Windows 11`) in the right visual order.
3. **Preserve the wording.** Only invisible controls (or `dir` / `<bdi>` markup) are added; no text changes.
4. **Never inside URLs, code or identifiers**: not inside code spans or blocks, link destinations, HTML tags, or a
   token such as `U+0627`, `t3a_tip.dll`, `v1.1.5`. Isolates go around the whole token or code span.
5. **HTML: native first.** Use `dir` and `<bdi>` where HTML is rendered (the Settings window). Inside elements
   that hold only text (`<option>`, attribute values) and in plain text, use the Unicode controls. GitHub keeps
   `dir` but strips `<bdi>`/`<bdo>`, so Markdown uses `<div dir="rtl">` plus Unicode isolates.

**How:** `cd tools/pipeline && uv run t3ap bidi` formats every tracked `.md`/`.html` that holds Arabic (or pass
paths); `uv run t3ap bidi --check` lists what still needs it. `tests/test_bidi.py::test_repository_docs_are_formatted`
fails the pipeline tests (and CI) when a document is not formatted. Run it after writing release notes and before a
release; then the GitHub release body uses the formatted `docs/releases/vX.Y.Z.md`.
