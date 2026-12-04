"""Unicode BiDi formatting of mixed Arabic/English documentation (CLAUDE.md, "BiDi" rule).

Markdown (release notes, docs): each paragraph gets the base direction of the majority of its strong letters
(ties: left to right, the docs' default). Runs of the other direction are isolated with Unicode controls
(RLI…PDI for Arabic inside English, LRI…PDI for Latin inside Arabic). A right-to-left top-level paragraph is
wrapped in `<div dir="rtl">` (GitHub keeps `dir`; it strips `<bdi>`/`<bdo>`), a right-to-left list item, heading,
quote or table cell in RLI…PDI. HTML (the Settings window): opposite runs go in `<bdi>`.

Never inside code spans, fenced or indented code, URLs, link destinations, HTML tags or identifiers: a Latin
run grows to the whole token it belongs to (`U+0627`, `t3a_tip.dll`, `v1.1.5`) and takes a version or number
that follows it after one space (`Windows 11`, `Type3arabi 1.1.5`). Idempotent: text already inside isolates
or `<bdi>` is left alone, so `t3ap bidi --check` finds nothing after `t3ap bidi`.
"""
import re
import subprocess
import sys
import unicodedata
from pathlib import Path

from .sources import REPO

LRM, RLM = "‎", "‏"
LRI, RLI, FSI, PDI = "⁦", "⁧", "⁨", "⁩"
OPENERS = {LRI: "L", RLI: "R", FSI: None}
CONTROLS = set("‎‏؜‪‫‬‭‮⁦⁧⁨⁩")
BRACKETS = {")": "(", "]": "[", "}": "{", "»": "«", "”": "“"}
OPEN_BRACKETS = {v: k for k, v in BRACKETS.items()}
# Characters that stay part of a Latin token (identifiers, versions, paths, keys, Arabizi apostrophes).
TOKEN = set("0123456789_.-+/\\:#@$%&=^|'’")
TRAILING_PUNCT = set(".,:;!?-'’")
SPLIT_IN_LTR = set(",;/·|→←⇄↔")
NUMBER = re.compile(r" (\d+(?:[.,/:\-]\d+)*[A-Za-z]?)(?![\w])")


def strong(c):
    """'L', 'R' or None (controls and marks count as neutral here)."""
    if c in CONTROLS:
        return None
    b = unicodedata.bidirectional(c)
    if b == "L":
        return "L"
    if b in ("R", "AL"):
        return "R"
    return None


def first_strong(s):
    for c in s:
        d = strong(c)
        if d:
            return d
    return None


# ---------------------------------------------------------------- units: characters and protected atoms

_MD_ATOM = re.compile(
    r"(?P<code>(`+)[\s\S]*?(?<!`)\2(?!`))"
    r"|(?P<auto><(?:https?|mailto):[^>\s]+>)"
    r"|(?P<dest>\]\([^)\s]*(?:\s+\"[^\"]*\")?\))"
    r"|(?P<tag></?[A-Za-z][^<>]*>)"
    r"|(?P<url>https?://[^\s<>()\[\]`]*[^\s<>()\[\]`.,;:!?'\"])"
)


def _isolate_end(s, i):
    """Index after the PDI matching the isolate opener at s[i] (or len(s) if unclosed)."""
    depth = 0
    for j in range(i, len(s)):
        if s[j] in OPENERS:
            depth += 1
        elif s[j] == PDI:
            depth -= 1
            if depth == 0:
                return j + 1
    return len(s)


def _units(s, markdown=True):
    """Split s into units (start, end, kind, direction). kind: 'c' character, 'atom' (moves with a run of its
    direction), 'wall' (ends any run: tags, link destinations, existing isolates)."""
    out = []
    i = 0
    atoms = {}
    if markdown:
        for m in _MD_ATOM.finditer(s):
            atoms[m.start()] = m
    while i < len(s):
        c = s[i]
        if c in OPENERS:
            j = _isolate_end(s, i)
            out.append((i, j, "wall", None))
            i = j
            continue
        m = atoms.get(i)
        if m:
            kind = m.lastgroup
            if kind == "code":
                ticks = len(m.group(2))
                # code is technical text: left to right unless it is Arabic text (no Latin letter, no ASCII digit)
                body = m.group(0)[ticks:-ticks]
                dirs = {strong(ch) for ch in body}
                arabic = "R" in dirs and "L" not in dirs and not any(ch.isascii() and ch.isdigit() for ch in body)
                out.append((i, m.end(), "atom", "R" if arabic else "L"))
            elif kind in ("auto", "url"):
                out.append((i, m.end(), "atom", "L"))
            else:
                out.append((i, m.end(), "wall", None))
            i = m.end()
            continue
        out.append((i, i + 1, "c", strong(c)))
        i += 1
    return out


def _letters(s, markdown=True):
    """Strong letters of s in order (code spans and existing isolates count; URLs, tags, destinations do not)."""
    out = []
    for a, b, kind, d in _units(s, markdown):
        if kind == "c":
            if d:
                out.append(d)
        elif kind == "atom" or (kind == "wall" and s[a] in OPENERS):
            text = s[a:b]
            if kind == "atom" and (text.startswith("<") or "://" in text):
                continue
            out.extend(x for x in map(strong, text) if x)
    return out


def _dominates(n, d, other):
    return n[d] >= 2 * n[other] and n[d] - n[other] >= 10


def base_direction(s, markdown=True, default=None):
    """The paragraph's direction: its first strong letter (UAX #9 P2), unless the other direction clearly dominates
    (twice as many letters and 10 more, e.g. an Arabic sentence that starts with "Windows"). With `default` (table
    cells, which GitHub always lays out left to right) that direction holds unless the other one dominates."""
    letters = _letters(s, markdown)
    n = {"L": letters.count("L"), "R": letters.count("R")}
    first = default or (letters[0] if letters else "L")
    other = "R" if first == "L" else "L"
    return other if _dominates(n, other, first) else first


# ---------------------------------------------------------------- runs of the opposite direction


def _runs(s, base, markdown=True):
    """(start, end) spans of s holding text of the direction opposite to base, ready to isolate."""
    want = "R" if base == "L" else "L"
    units = _units(s, markdown)
    runs = []
    cur = None  # [start, end] of the current run
    quote = 0  # depth of «…» (an Arabic quotation stays one run)
    for a, b, kind, d in units:
        if kind == "c" and s[a] == "«":
            quote += 1
        elif kind == "c" and s[a] == "»":
            quote = max(0, quote - 1)
        # In English text, list separators and arrows split Arabic items ("طيب, مصاري", "ص/ق", "ہ → ه") and an
        # LRM ends an Arabic run; in Arabic text the Arabic comma splits Latin items and an RLM ends a Latin run.
        if want == "R":
            split = kind == "c" and (s[a] == LRM or (quote == 0 and s[a] in SPLIT_IN_LTR))
        else:
            split = kind == "c" and s[a] in (RLM, "،", "؛")
        if kind == "wall" or d == base or split:
            if cur:
                runs.append(cur)
                cur = None
        elif d == want:
            if cur:
                cur[1] = b
            else:
                cur = [a, b]
    if cur:
        runs.append(cur)
    wall = _wall_mask(s, units)
    out = []
    for a, b in runs:
        if want == "R":
            while b < len(s) and unicodedata.category(s[b]) == "Mn":
                b += 1
        else:
            a, b = _grow_token(s, a, b, wall)
        out.extend(_balanced(s, a, b, want, wall))
    return out


def _wall_mask(s, units):
    mask = [False] * len(s)
    for a, b, kind, _ in units:
        if kind != "c":
            for k in range(a, b):
                mask[k] = True
    return mask


def _grow_token(s, a, b, wall):
    while a > 0 and not wall[a - 1] and s[a - 1] in TOKEN:
        a -= 1
    while a < b and s[a] in TRAILING_PUNCT and not s[a].isalnum() and s[a] not in "'’":
        a += 1
    while b < len(s) and not wall[b] and (s[b] in TOKEN or strong(s[b]) == "L"):
        b += 1
    m = NUMBER.match(s, b)
    if m and not any(wall[b : m.end()]):
        b = m.end()
    while b > a and s[b - 1] in TRAILING_PUNCT and strong(s[b - 1]) is None:
        b -= 1
    return a, b


def _unbalanced(t):
    stack, bad = [], []
    for k, c in enumerate(t):
        if c in OPEN_BRACKETS:
            stack.append(k)
        elif c in BRACKETS:
            if stack and t[stack[-1]] == BRACKETS[c]:
                stack.pop()
            else:
                bad.append(k)
    return sorted(bad + stack)


def _balanced(s, a, b, want, wall):
    """Grow [a, b) to take in the partner of a bracket it holds alone, over neutral text; split it at a bracket
    that has no partner nearby. Returns spans that each start and end on a letter of direction `want`."""
    for _ in range(4):
        bad = _unbalanced(s[a:b])
        if not bad:
            return [(a, b)]
        k = a + bad[0]
        c = s[k]
        if c in BRACKETS:  # a closer: look left for its opener
            j = a - 1
            while j >= 0 and not wall[j] and strong(s[j]) is None and s[j] != BRACKETS[c]:
                j -= 1
            if j >= 0 and not wall[j] and s[j] == BRACKETS[c]:
                a = j
                continue
        else:
            j = b
            while j < len(s) and not wall[j] and strong(s[j]) is None and s[j] != OPEN_BRACKETS[c]:
                j += 1
            if j < len(s) and not wall[j] and s[j] == OPEN_BRACKETS[c]:
                b = j + 1
                continue
        # split at the lone bracket
        out = []
        for x, y in ((a, k), (k + 1, b)):
            while x < y and strong(s[x]) != want and not wall[x]:
                x += 1
            while y > x and strong(s[y - 1]) != want and unicodedata.category(s[y - 1]) != "Mn" and not wall[y - 1]:
                y -= 1
            if x < y and any(strong(ch) == want for ch in s[x:y]):
                out.extend(_balanced(s, x, y, want, wall))
        return out
    return [(a, b)]


_QUOTE = re.compile(r"«([^«»\n]*)»")


def isolate_runs(s, base, markdown=True, html=False):
    """s with every opposite-direction run isolated. In English text, an Arabic «quotation» that also holds Latin
    (an Arabic UI string naming a key) becomes one right-to-left isolate with its Latin isolated inside."""
    if base == "L" and not html:
        mask = _wall_mask(s, _units(s, markdown))
        for m in _QUOTE.finditer(s):
            body = m.group(1)
            if any(mask[m.start() : m.end()]) or not body or body[0] in OPENERS:
                continue
            letters = _letters(body, markdown)
            nl, nr = letters.count("L"), letters.count("R")
            if nl and letters[0] == "R" and nr >= 2 * nl:
                inner = RLI + isolate_runs(body, "R", markdown) + PDI
                return (
                    isolate_runs(s[: m.start()], base, markdown)
                    + "«" + inner + "»"
                    + isolate_runs(s[m.end() :], base, markdown)
                )
    return _isolate_plain(s, base, markdown, html)


def _isolate_plain(s, base, markdown=True, html=False):
    want = "R" if base == "L" else "L"
    pieces, last = [], 0
    for a, b in _runs(s, base, markdown):
        pieces.append(s[last:a])
        if html:
            pieces.append("<bdi>" + s[a:b] + "</bdi>")
        else:
            pieces.append((RLI if want == "R" else LRI) + s[a:b] + PDI)
        last = b
    pieces.append(s[last:])
    return "".join(pieces)


def _whole_isolate(s):
    """(lead, inner, tail) when s is one RLI…PDI isolate apart from surrounding spaces, else None."""
    t = s.strip()
    if t.startswith(RLI) and _isolate_end(t, 0) == len(t):
        lead = s[: len(s) - len(s.lstrip())]
        tail = s[len(s.rstrip()) :]
        return lead, t[1:-1], tail
    return None


def format_inline(s, block_rtl_ok=False, default=None):
    """One paragraph's text. Returns (text, base). With block_rtl_ok the caller wraps a right-to-left paragraph
    in a block with dir="rtl"; otherwise a right-to-left paragraph is wrapped in RLI…PDI."""
    whole = _whole_isolate(s)
    if whole:
        lead, inner, tail = whole
        return lead + RLI + isolate_runs(inner, "R") + PDI + tail, "R"
    base = base_direction(s, default=default)
    if base == "L":
        return isolate_runs(s, "L"), "L"
    t = isolate_runs(s, "R")
    if block_rtl_ok:
        return t, "R"
    lead = t[: len(t) - len(t.lstrip())]
    tail = t[len(t.rstrip()) :]
    core = t.strip()
    if not core:
        return t, "R"
    return lead + RLI + core + PDI + tail, "R"


# ---------------------------------------------------------------- Markdown blocks

FENCE = re.compile(r"^\s*(?:>\s*)*(?:(?:[-*+]|\d+[.)])\s+)?(`{3,}|~{3,})")
HEADING = re.compile(r"^(\s{0,3}#{1,6}\s+)(.*?)(\s+#+\s*)?$")
LIST = re.compile(r"^(\s*(?:[-*+]|\d+[.)])\s+(?:\[[ xX]\]\s+)?)")
QUOTE = re.compile(r"^((?:\s*>\s?)+)")
DELIM = re.compile(r"^\s*\|?\s*:?-{1,}:?\s*(\|\s*:?-{1,}:?\s*)*\|?\s*$")
REFDEF = re.compile(r"^\s{0,3}\[[^\]]+\]:\s")
HR = re.compile(r"^\s{0,3}([-*_])(\s*\1){2,}\s*$")
HTML_LINE = re.compile(r"^\s*</?[A-Za-z][^<>]*>\s*$")
DIV_OPEN = '<div dir="rtl">'


def _split_cells(line):
    """Cell spans (start, end) of a table row, outside code spans and escapes."""
    spans, start, i, tick = [], None, 0, 0
    body = line
    lead = len(body) - len(body.lstrip())
    i = lead
    if i < len(body) and body[i] == "|":
        i += 1
    start = i
    while i < len(body):
        c = body[i]
        if c == "\\":
            i += 2
            continue
        if c == "`":
            n = len(body[i:]) - len(body[i:].lstrip("`"))
            close = body.find("`" * n, i + n)
            i = close + n if close >= 0 else i + n
            continue
        if c == "|":
            spans.append((start, i))
            start = i + 1
        i += 1
    if start < len(body) and body[start:].strip():
        spans.append((start, len(body)))
    return spans


def _format_cell(text):
    lead = text[: len(text) - len(text.lstrip())]
    tail = text[len(text.rstrip()) :]
    core = text.strip()
    if not core or not any(strong(c) for c in core):
        return text
    out, _ = format_inline(core, default="L")
    return lead + out + tail


def format_markdown(text):
    nl = "\r\n" if "\r\n" in text else "\n"
    lines = text.replace("\r\n", "\n").split("\n")
    out = []
    i = 0
    fence = None
    in_div = False
    prev_kind = None  # kind of the previous non-blank block: 'list' keeps indented paragraphs as text
    while i < len(lines):
        line = lines[i]
        if fence:
            out.append(line)
            m = FENCE.match(line)
            if m and m.group(1)[0] == fence[0] and len(m.group(1)) >= len(fence) and not line.strip()[len(m.group(1)) :].strip():
                fence = None
            i += 1
            continue
        m = FENCE.match(line)
        if m:
            fence = m.group(1)
            out.append(line)
            prev_kind = "code"
            i += 1
            continue
        stripped = line.strip()
        if not stripped:
            out.append(line)
            i += 1
            continue
        if stripped == DIV_OPEN:
            in_div = True
            out.append(line)
            i += 1
            continue
        if stripped == "</div>" and in_div:
            in_div = False
            out.append(line)
            i += 1
            continue
        if HTML_LINE.match(line) or REFDEF.match(line) or HR.match(line):
            out.append(line)
            i += 1
            continue
        if (line.startswith("    ") or line.startswith("\t")) and prev_kind not in ("list",) and (
            i == 0 or not lines[i - 1].strip()
        ):
            # indented code block
            while i < len(lines) and (not lines[i].strip() or lines[i].startswith("    ") or lines[i].startswith("\t")):
                out.append(lines[i])
                i += 1
            prev_kind = "code"
            continue
        # tables
        if "|" in line and i + 1 < len(lines) and DELIM.match(lines[i + 1]) and "-" in lines[i + 1]:
            while i < len(lines) and "|" in lines[i] and lines[i].strip():
                row = lines[i]
                if DELIM.match(row):
                    out.append(row)
                else:
                    pieces, last = [], 0
                    for a, b in _split_cells(row):
                        pieces.append(row[last:a])
                        pieces.append(_format_cell(row[a:b]))
                        last = b
                    pieces.append(row[last:])
                    out.append("".join(pieces))
                i += 1
            prev_kind = "table"
            continue
        h = HEADING.match(line)
        if h:
            body, _ = format_inline(h.group(2))
            out.append(h.group(1) + body + (h.group(3) or ""))
            prev_kind = "heading"
            i += 1
            continue
        # a paragraph: first line + continuation lines
        q = QUOTE.match(line)
        qprefix = q.group(1) if q else ""
        rest = line[len(qprefix) :]
        lm = LIST.match(rest)
        lprefix = lm.group(1) if lm else ""
        kind = "list" if lm else ("quote" if qprefix else ("text" if prev_kind == "list" and line[:1].isspace() else "p"))
        prefixes = [qprefix + lprefix]
        contents = [rest[len(lprefix) :]]
        i += 1
        while i < len(lines):
            nxt = lines[i]
            if not nxt.strip() or FENCE.match(nxt) or HEADING.match(nxt) or HTML_LINE.match(nxt) or HR.match(nxt):
                break
            nq = QUOTE.match(nxt)
            nqp = nq.group(1) if nq else ""
            if bool(nqp) != bool(qprefix):
                break
            nrest = nxt[len(nqp) :]
            if LIST.match(nrest):
                break
            if "|" in nxt and i + 1 < len(lines) and DELIM.match(lines[i + 1]):
                break
            ind = nrest[: len(nrest) - len(nrest.lstrip())]
            prefixes.append(nqp + ind)
            contents.append(nrest[len(ind) :])
            i += 1
        joined = "\n".join(contents)
        block_ok = kind == "p"
        new, base = format_inline(joined, block_rtl_ok=block_ok or in_div)
        new_lines = new.split("\n")
        assert len(new_lines) == len(contents)
        body = [p + c for p, c in zip(prefixes, new_lines)]
        if base == "R" and block_ok and not in_div:
            if out and out[-1].strip():
                out.append("")
            out.extend([DIV_OPEN, ""] + body + ["", "</div>"])
            if i < len(lines) and lines[i].strip():
                out.append("")
        else:
            out.extend(body)
        prev_kind = "list" if kind in ("list", "text") and (kind == "list" or prev_kind == "list") else kind
    return nl.join(out)


# ---------------------------------------------------------------- HTML (the Settings window)

_HTML_TOKEN = re.compile(r"<!--[\s\S]*?-->|<[^<>]+>")
SKIP_TAGS = {"script", "style", "code", "kbd", "pre", "textarea", "bdi", "bdo", "svg", "title", "samp", "var"}
# The Settings window's style sheet lays <small> out left to right, isolated (its English line).
LTR_TAGS = {"small"}
# Elements whose content is plain text (tags inside are dropped): Unicode isolates instead of <bdi>.
TEXT_ONLY = {"option"}
VOID = {"input", "br", "img", "meta", "link", "hr", "source", "wbr", "area", "base", "col", "embed", "track"}


def _attr(tag, name):
    m = re.search(r"\b" + name + r"\s*=\s*\"([^\"]*)\"", tag)
    return m.group(1) if m else None


def format_html(text):
    out, last = [], 0
    stack = [("root", "R" if _attr(text[:400], "dir") == "rtl" else "L", False)]
    for m in _HTML_TOKEN.finditer(text):
        seg = text[last : m.start()]
        out.append(_html_segment(seg, stack[-1]))
        tag = m.group(0)
        out.append(tag)
        last = m.end()
        if tag.startswith("<!--") or tag.startswith("<!"):
            continue
        name = re.match(r"</?\s*([A-Za-z0-9-]+)", tag)
        if not name:
            continue
        name = name.group(1).lower()
        if tag.startswith("</"):
            for k in range(len(stack) - 1, 0, -1):
                if stack[k][0] == name:
                    del stack[k:]
                    break
            continue
        if name in VOID or tag.endswith("/>"):
            continue
        ctx, skip = stack[-1][1], stack[-1][2]
        lang, d = _attr(tag, "lang"), _attr(tag, "dir")
        if d in ("ltr", "rtl"):
            ctx = "L" if d == "ltr" else "R"
        elif lang:
            ctx = "R" if lang.startswith("ar") else "L"
        elif name in LTR_TAGS:
            ctx = "L"
        if name in SKIP_TAGS:
            skip = True
        stack.append((name, ctx, "text" if name in TEXT_ONLY else skip))
    seg = text[last:]
    out.append(_html_segment(seg, stack[-1]))
    return "".join(out)


def _html_segment(seg, frame):
    _, ctx, mode = frame
    if not seg.strip() or mode is True:
        return seg
    return isolate_runs(seg, ctx, markdown=False, html=mode != "text")


# ---------------------------------------------------------------- files and CLI

EXCLUDE = ("target/", "website/", "pipeline_data/", "node_modules/", "data/fixtures/", ".claude/")


def doc_files():
    """Tracked Markdown and HTML documents that hold Arabic (the Settings window included)."""
    try:
        names = subprocess.run(
            ["git", "ls-files", "*.md", "*.html"], cwd=REPO, capture_output=True, text=True, check=True
        ).stdout.split("\n")
    except (OSError, subprocess.CalledProcessError):
        names = [str(p.relative_to(REPO)).replace("\\", "/") for p in REPO.rglob("*") if p.suffix in (".md", ".html")]
    files = []
    for n in names:
        if not n or n.startswith(EXCLUDE):
            continue
        p = REPO / n
        if p.is_file() and re.search("[؀-ۿ]", p.read_text(encoding="utf-8")):
            files.append(p)
    return sorted(files)


def format_text(path, text):
    return format_html(text) if Path(path).suffix == ".html" else format_markdown(text)


def run(paths=None, check=False):
    files = [Path(p).resolve() for p in paths] if paths else doc_files()
    changed = []
    for p in files:
        raw = p.read_bytes().decode("utf-8")
        new = format_text(p, raw)
        if new != raw:
            changed.append(p)
            if not check:
                p.write_bytes(new.encode("utf-8"))
    for p in changed:
        print(("needs BiDi formatting: " if check else "formatted: ") + str(p.relative_to(REPO) if p.is_relative_to(REPO) else p))
    if check and changed:
        print("run: cd tools/pipeline && uv run t3ap bidi", file=sys.stderr)
        return 1
    return 0
