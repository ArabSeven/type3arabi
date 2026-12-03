"""fetch stage (docs/04 §2 stage 1): download sources into pipeline_data/raw/<id>/.

- FineWeb-2 (monolingual Arabic): streams parquet row groups over HTTP (no full-shard download) until
  the per-group token cap is reached; writes raw/fineweb2/<group>.<config>.txt (one text line per line).
- Parallel Arabizi corpora: downloads and converts to raw/<id>/pairs.tsv with columns
  `latin \t arabic \t dialect \t split` (split = deterministic 80/10/10 by row hash, sources.split_row).

Only sources whose status allows fetching in the chosen mode are touched (AGENTS.md R14).
"""
import hashlib
import io
import json
import re
import time
import urllib.request
from pathlib import Path

from . import sources

REPO = Path(__file__).resolve().parents[4]
PIPELINE_DATA = REPO / "pipeline_data"
RAW_DIR = PIPELINE_DATA / "raw"

# Dialect group -> FineWeb-2 configs (docs/04 §4; only configs that exist on the hub).
FINEWEB_CONFIGS = {
    "msa": ["arb_Arab"],
    "lev": ["apc_Arab"],
    "egy": ["arz_Arab"],
    "glf": ["ars_Arab"],
    "irq": ["acm_Arab"],
    "mag": ["ary_Arab", "aeb_Arab", "arq_Arab"],
}
# Whitespace-token caps per group. Dialect subsets are small; take everything up to the cap.
TOKEN_CAPS = {"msa": 60_000_000, "lev": 60_000_000, "egy": 50_000_000, "glf": 30_000_000,
              "irq": 30_000_000, "mag": 40_000_000}

HF = "https://huggingface.co"


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        while chunk := f.read(1 << 20):
            h.update(chunk)
    return h.hexdigest()


def http_get(url: str, retries: int = 4) -> bytes:
    for attempt in range(retries):
        try:
            req = urllib.request.Request(url, headers={"User-Agent": "t3ap/0.1"})
            with urllib.request.urlopen(req, timeout=120) as r:
                return r.read()
        except Exception:  # noqa: BLE001 - network hiccups: retry with backoff
            if attempt == retries - 1:
                raise
            time.sleep(2 ** attempt)
    raise RuntimeError("unreachable")


# --------------------------------------------------------------------------------------------
# Monolingual Arabic text (docs/04 §4): pinned files, each checked against its SHA-256.

SHAMI = "https://raw.githubusercontent.com/GU-CLASP/shami-corpus/897e088f3352bcf964d98ebc650a5a192fe2d1a5/Data/"
MONO_ARABIC_FILES = {
    # Apache-2.0; commit of 2018-02-13 (the LREC 2018 release). File names are the repository's own.
    "shami-corpus": [
        (SHAMI + "Lebanees.txt", "Lebanees.txt", "ae1d349c39c217416fd38c50aebdc45125f76a3a5b4ec5e98a8cbbf93c1a3751"),
        (SHAMI + "Palestinian.txt", "Palestinian.txt",
         "c9721dd658286e53a9765fd700168d9d2cd98d2f7be781a493969a449b1c37e9"),
        (SHAMI + "jordinian.txt", "jordinian.txt", "a3949b16152538abdf7715ff9468ce0fde485613c3a4c349051f7ef5b9122d47"),
        (SHAMI + "syrian.txt", "syrian.txt", "ff25c69acaf77879642d899f45b191c58b7968a27c2933e6167c9ce5ad1574ec"),
    ],
    # CC BY-NC-SA 4.0; the North Levantine side only, from the same-license HF mirror of the LINDAT record.
    "ufal-north-levantine": [
        (f"{HF}/datasets/FrancophonIA/UFAL_Parallel_Corpus_of_North_Levantine_1.0/resolve/main/apc.txt", "apc.txt",
         "3201e60612f06db0ef502fa538b0a515a638c7541d05afedbd0d75d6aca5409d"),
    ],
}


def fetch_mono_arabic(src: dict, manifest: dict) -> bool:
    """Download the pinned text files of a mono_arabic source into raw/<id>/ (kept if already verified)."""
    files = MONO_ARABIC_FILES.get(src["id"])
    if not files:
        return False
    out_dir = RAW_DIR / src["id"]
    out_dir.mkdir(parents=True, exist_ok=True)
    entry = {}
    for url, name, sha in files:
        path = out_dir / name
        if not (path.exists() and sha256_file(path) == sha):
            data = http_get(url)
            got = hashlib.sha256(data).hexdigest()
            if got != sha:
                raise RuntimeError(f"{name}: SHA-256 {got} does not match the pinned {sha}")
            path.write_bytes(data)
        entry[name] = {"sha256": sha, "bytes": path.stat().st_size, "url": url}
    manifest["sources"][src["id"]] = {"files": entry}
    print(f"  [{src['id']}] {len(files)} file(s) verified")
    return True


# --------------------------------------------------------------------------------------------
# FineWeb-2

def fetch_fineweb(manifest: dict) -> None:
    import pyarrow.parquet as pq
    from huggingface_hub import HfFileSystem

    fs = HfFileSystem()
    out_dir = RAW_DIR / "fineweb2"
    out_dir.mkdir(parents=True, exist_ok=True)
    per_group = {}
    for group, configs in FINEWEB_CONFIGS.items():
        cap = TOKEN_CAPS[group]
        tokens = 0
        for cfg in configs:
            if tokens >= cap:
                break
            out = out_dir / f"{group}.{cfg}.txt"
            done_marker = out.with_suffix(".done")
            if done_marker.exists():
                tokens += int(done_marker.read_text())
                print(f"  [fineweb2 {group}/{cfg}] cached ({int(done_marker.read_text()):,} tokens)")
                continue
            files = sorted(fs.glob(f"datasets/HuggingFaceFW/fineweb-2/data/{cfg}/train/*.parquet"))
            cfg_tokens = 0
            with out.open("w", encoding="utf-8", newline="\n") as w:
                for path in files:
                    if tokens + cfg_tokens >= cap:
                        break
                    with fs.open(path, "rb", block_size=16 << 20) as fh:
                        pf = pq.ParquetFile(fh)
                        for rg in range(pf.num_row_groups):
                            if tokens + cfg_tokens >= cap:
                                break
                            texts = pf.read_row_group(rg, columns=["text"]).column("text").to_pylist()
                            for t in texts:
                                for line in t.splitlines():
                                    line = line.strip()
                                    if line:
                                        w.write(line + "\n")
                                        cfg_tokens += line.count(" ") + 1
                            print(f"  [fineweb2 {group}/{cfg}] row group {rg + 1}/{pf.num_row_groups}: "
                                  f"{tokens + cfg_tokens:,} tokens", flush=True)
            done_marker.write_text(str(cfg_tokens))
            tokens += cfg_tokens
        per_group[group] = tokens
    manifest["sources"]["fineweb2"] = {
        "revision": "main",
        "token_caps": TOKEN_CAPS,
        "tokens_per_group": per_group,
        "files": {p.name: {"sha256": sha256_file(p), "bytes": p.stat().st_size}
                  for p in sorted(out_dir.glob("*.txt"))},
    }


# --------------------------------------------------------------------------------------------
# Parallel corpora -> pairs.tsv

def write_pairs(sid: str, rows, manifest: dict) -> None:
    out_dir = RAW_DIR / sid
    out_dir.mkdir(parents=True, exist_ok=True)
    out = out_dir / "pairs.tsv"
    n = {"train": 0, "dev": 0, "test": 0}
    with out.open("w", encoding="utf-8", newline="\n") as w:
        for row in rows:
            # (latin, arabic, dialect) or (latin, arabic, dialect, split_key): rows sharing a key (e.g. the
            # spelling variants of one word, or one sentence) always land in the same split.
            latin, arabic, dialect = row[:3]
            latin = " ".join(str(latin or "").split())
            arabic = " ".join(str(arabic or "").split())
            if not latin or not arabic or latin.lower() == "nan" or arabic.lower() == "nan":
                continue
            key = row[3] if len(row) > 3 else latin + "\t" + arabic
            split = sources.split_row(key)
            n[split] += 1
            w.write(f"{latin}\t{arabic}\t{dialect}\t{split}\n")
    manifest["sources"][sid] = {"sha256": sha256_file(out), "pairs": n}
    print(f"  [{sid}] {sum(n.values()):,} pairs (train {n['train']}, dev {n['dev']}, test {n['test']})")


def hf_parquet_rows(dataset: str):
    import pyarrow.parquet as pq

    meta = json.loads(http_get(f"https://datasets-server.huggingface.co/parquet?dataset={dataset}"))
    for f in meta.get("parquet_files", []):
        table = pq.read_table(io.BytesIO(http_get(f["url"])))
        yield from table.to_pylist()


def hf_gated_rows(dataset: str):
    """Rows of a gated HF dataset: the Owner accepts its terms on the website and signs in once on this PC
    (`uv run hf auth login`, token saved by huggingface_hub) or sets HF_TOKEN."""
    from huggingface_hub import HfFileSystem, get_token
    import pyarrow.parquet as pq

    token = get_token()  # HF_TOKEN if set, else the token saved by `hf auth login`
    if not token:
        raise RuntimeError(f"{dataset} is gated: accept its terms on huggingface.co, then run `uv run hf auth login`")
    fs = HfFileSystem(token=token)
    files = sorted(fs.glob(f"datasets/{dataset}/**/*.parquet"))
    if not files:
        raise RuntimeError(f"{dataset}: no parquet files visible (terms not accepted?)")
    for path in files:
        with fs.open(path, "rb") as fh:
            yield from pq.read_table(fh).to_pylist()


def _script_share(text: str) -> tuple[float, float]:
    letters = [c for c in text if c.isalpha()]
    if not letters:
        return 0.0, 0.0
    arabic = sum("؀" <= c <= "ۿ" for c in letters)
    latin = sum(c.isascii() for c in letters)
    return arabic / len(letters), latin / len(letters)


def fetch_mono_arabizi(src: dict, manifest: dict) -> bool:
    """Monolingual Arabizi (self-training input, docs/04 §6.4) -> raw/<id>/arabizi.txt, one text per line.
    Rows that are mostly Arabic script are dropped."""
    sid = src["id"]
    if sid not in ("nilechat-arabizi-egy", "nilechat-arabizi-mor"):
        return False
    out_dir = RAW_DIR / sid
    out_dir.mkdir(parents=True, exist_ok=True)
    out = out_dir / "arabizi.txt"
    n = 0
    with out.open("w", encoding="utf-8", newline="\n") as w:
        for r in hf_gated_rows("UBC-NLP/" + sid):
            text = " ".join(str(r.get("text") or "").split())
            if text and _script_share(text)[1] > 0.8:
                w.write(text + "\n")
                n += 1
    manifest["sources"][sid] = {"sha256": sha256_file(out), "texts": n}
    print(f"  [{sid}] {n:,} Arabizi texts")
    return True


DODA_RAW = "https://raw.githubusercontent.com/darija-open-dataset/dataset/main/"


def doda_rows():
    """DODa (CC BY-NC 4.0): human sentence pairs + word lists with Latin spelling variants. The synthetic
    DODa-500K rows are not used."""
    import csv

    text = http_get(DODA_RAW + "sentences/sentences.csv").decode("utf-8")
    for r in csv.DictReader(io.StringIO(text)):
        yield r.get("darija"), r.get("darija_ar"), "MAG", r.get("darija_ar") or ""
    listing = json.loads(http_get("https://api.github.com/repos/darija-open-dataset/dataset/git/trees/main?recursive=1"))
    for item in listing.get("tree", []):
        path = item.get("path", "")
        if not path.endswith(".csv") or not path.startswith(("syntactic categories/", "semantic categories/")):
            continue
        rows = list(csv.DictReader(io.StringIO(http_get(DODA_RAW + path.replace(" ", "%20")).decode("utf-8"))))
        if not rows or "darija_ar" not in rows[0]:
            continue  # e.g. conjugation tables: Latin only
        variant_cols = [c for c in rows[0] if re.fullmatch(r"n\d+", c or "")]
        for r in rows:
            ar = (r.get("darija_ar") or "").strip()
            for c in variant_cols:
                if (r.get(c) or "").strip():
                    yield r[c], ar, "MAG", "w:" + ar


def tarc_rows():
    """TArC (CC BY-NC-SA 4.0): token rows (arabish, class, CODA) with `<eos>` between sentences. Only `arabizi`
    tokens are kept, on both sides, so the sentence stays token-aligned."""
    import csv

    text = http_get("https://raw.githubusercontent.com/eligugliotta/tarc/master/tarc.tsv").decode("utf-8")
    lat, ara = [], []
    for r in csv.DictReader(io.StringIO(text), delimiter="\t"):
        if r.get("arabish") == "<eos>":
            if lat:
                yield " ".join(lat), " ".join(ara), "MAG", " ".join(ara)
            lat, ara = [], []
            continue
        a, c = (r.get("arabish") or "").strip(), (r.get("CODA") or "").strip()
        # Skip user names / numbers glued to words (e.g. "m5abbi2361").
        if r.get("class") != "arabizi" or not a or not c or " " in a or " " in c or re.search(r"\d{3}", a):
            continue
        lat.append(a)
        ara.append(c)
    if lat:
        yield " ".join(lat), " ".join(ara), "MAG", " ".join(ara)


def fetch_parallel(src: dict, manifest: dict) -> bool:
    sid = src["id"]
    if sid == "akhanafer-levantine":
        rows = ((r["arabizi"], r["arabic"], "LEV") for r in hf_parquet_rows("akhanafer/arabic-to-arabizi"))
    elif sid == "elkababi-darija":
        rows = ((r["darija_Latn"], r["darija_Arab_new"], "MAG")
                for r in hf_parquet_rows("elkababi2/Darija-Text-Ar-Arabizi"))
    elif sid == "arabizikit-corpus":
        dmap = {"egyptian": "EGY", "levantine": "LEV", "gulf": "GLF", "maghrebi": "MAG", "msa": "MSA"}

        def kit_rows():
            for r in hf_parquet_rows("rabeeeehh/arabizi-kit-corpus"):
                for e in r.get("entries") or []:
                    yield e.get("arabizi"), e.get("reference"), dmap.get(str(e.get("dialect")).lower(), "MSA")
        rows = kit_rows()
    elif sid == "talafha-jordanian":
        import openpyxl

        data = http_get("https://raw.githubusercontent.com/bashartalafha/Arabizi-Transliteration/master/"
                        "Arabizi-Arabic%20Parallel%20corpora.xlsx")
        wb = openpyxl.load_workbook(io.BytesIO(data), read_only=True)

        def xlsx_rows():
            for ws in wb.worksheets:
                for i, row in enumerate(ws.iter_rows(values_only=True)):
                    if i == 0 or not row or len(row) < 2:
                        continue
                    a, b = row[0], row[1]
                    # Column order differs between sheets: detect which side is Latin.
                    if isinstance(a, str) and any("؀" <= c <= "ۿ" for c in a):
                        a, b = b, a
                    yield a, b, "LEV"
        rows = xlsx_rows()
    elif sid == "doda":
        rows = doda_rows()
    elif sid == "tarc":
        rows = tarc_rows()
    else:
        return False
    write_pairs(sid, rows, manifest)
    return True


# --------------------------------------------------------------------------------------------

def run(mode: str = "internal", only: str | None = None) -> int:
    RAW_DIR.mkdir(parents=True, exist_ok=True)
    lock = PIPELINE_DATA / "manifest.lock.json"
    manifest = {"mode": mode, "sources": {}}
    if lock.exists():
        old = json.loads(lock.read_text(encoding="utf-8"))
        if old.get("mode") == mode:
            manifest["sources"] = {k: v for k, v in old.get("sources", {}).items() if ":" not in k}
    todo = sources.fetchable(mode=mode)
    if only:
        todo = [s for s in todo if s["id"] == only]
    print(f"=== Stage 1: fetch ({mode} mode, {len(todo)} candidate sources) ===")
    for s in todo:
        sid = s["id"]
        try:
            if sid == "fineweb2":
                fetch_fineweb(manifest)
            elif s["kind"] == "parallel" and fetch_parallel(s, manifest):
                pass
            elif s["kind"] == "mono_arabizi" and fetch_mono_arabizi(s, manifest):
                pass
            elif s["kind"] == "mono_arabic" and fetch_mono_arabic(s, manifest):
                pass
            else:
                print(f"  [{sid}] no automated fetcher (kind={s['kind']}); skipped")
        except Exception as e:  # noqa: BLE001 - one unavailable source must not stop the build
            print(f"  [{sid}] FAILED: {e}")
            manifest["sources"][sid] = {"error": str(e)[:300]}
    manifest["fetched_at"] = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
    lock.write_text(json.dumps(manifest, indent=2, ensure_ascii=False), encoding="utf-8")
    print(f"  Wrote {lock}")
    return 0
