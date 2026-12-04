# Data sources survey, December 2026

Date: 2026-12-03. Agent: Claude (data research). Scope: license-appropriate data we have not used yet that could
improve the shipped model, plus a check of why common everyday words are mispredicted.
Licensing rule: AGENTS.md R14, ADR-0010, ADR-0011. Every license below was read from the primary source on
2026-12-03 (repository LICENSE file, Hugging Face card YAML, LINDAT or IEEE DataPort record, or the paper). An
aggregator or re-uploader's claim was not accepted on its own.

## 1. Summary

1. **Data is not what breaks everyday words; rules and ranking are.** In a new hand-written set of 158 everyday
   words (`data/eval/everyday.tsv`), every expected word is already in the rc2 lexicon. 157 of 158 are among the
   top 50 candidates, and 94.9% are in the top 5. Most misses come from two things: rule probabilities that
   training collapsed (final `-e` → ⁧ة⁩, `z` → ⁧ذ⁩), and the language model preferring a frequent MSA word with a
   short vowel over the long-vowel spelling (`mama` → ⁧مما⁩, `nhar` → ⁧نهر⁩). Details are in §5.
2. **New usable data (verified):** `shami-corpus` (Apache-2.0, Levantine chat text) and `ufal-north-levantine`
   (CC BY-NC-SA 4.0, North Levantine subtitle translations by native speakers). Together they add 1.64 M LEV
   tokens in a conversational register. Added to the LEV counts, they gave **LEV held-out top-1 65.1% → 65.7%**,
   smoke 85.5% → 86.4%, and everyday 80.4% → 81.0%. MAG dropped 0.1 pt and the size stayed in budget
   (59.20 MB).
3. **License change:** `akhanafer-levantine` is no longer provisional. The author granted permission on
   2026-09-26 (HF discussion #2) and added `license: cc-by-4.0` to the card. It is now approved/permissive.
4. **The Romanized-Arabic-5D data (arXiv 2608.02555) was released 2026-11-13, but without a data license.**
   VARabiziLex has about 1k human Egyptian Arabizi spellings, the only human EGY data found. It stays eval-only
   and was **not downloaded**. Owner action: ask the authors for CC BY 4.0.
5. **No EGY, GLF or IRQ parallel data with a compatible license exists** in anything we found. GLF and IRQ
   monolingual candidates were mostly platform scrapes (YouTube, Telegram, tweets) without an open license, or
   re-packaged with unclear provenance.

## 2. Candidate table

Verdicts: **approved** (license compatible, may shape the model), **nc** (approved, license_family nc),
**eval-only**, **blocked**, **owner-decision**. "Reg." = has an entry in `data/sources.toml` after this change.

| id / name | URL | License as stated (where) | Size | Dialects | Possible roles | Verdict | Expected value | Reg. |
|---|---|---|---|---|---|---|---|---|
| akhanafer-levantine (status change) | hf.co/datasets/akhanafer/arabic-to-arabizi | CC BY 4.0 (card YAML, added 2026-09-26) + author's permission in discussion #2 | 433 sentence pairs | LEV (Lebanese) | rules, tuning, eval | **approved** (was provisional) | removes one provisional dependency | yes |
| shami-corpus (SDC, LREC 2018) | github.com/GU-CLASP/shami-corpus | Apache-2.0 (repo LICENSE; the paper names this repo as the release) | 66k sentences, 0.92 M tokens | LEV (Syr, Pal, Jor, Leb) | lexicon, lm, charlm | **approved** (permissive). Caveat: texts come from Twitter and blogs | medium: chat-register LEV LM; measured | yes |
| ufal-north-levantine | hdl.handle.net/11234/1-5033 | CC BY-NC-SA 4.0 (LINDAT dc.rights) | 120.6k sentences, ~0.72 M tokens (apc side) | LEV (North: Syrian/Lebanese) | lexicon, lm, charlm | **nc** | medium: conversational human translations; measured | yes |
| VARabiziLex + VARabiziCues (romanized-arabic-5d) | hf.co/collections/VARabi/romanized-arabic-across-dialects | none on the HF cards; no LICENSE on GitHub AMR-KELEG/arabizi-across-dialects; CC BY 4.0 covers only the arXiv article | ~210 words × ~21 spellings; 189 sentences × several transliterations | EGY, LEV, MAG (Alg, Mor, Tun) | eval (rules if licensed) | **eval-only**, not fetched | high as a cross-dialect eval set (only human EGY data); ask for a license | yes (updated) |
| aradice | hf.co/collections/QCRI/aradice-… | CC BY-NC-SA 4.0 (each subset card) | 10k–100k rows per subset | EGY, LEV | lm | **nc**, not tested | low–medium: exam/benchmark register | yes |
| masc (transcripts) | ieee-dataport.org/open-access/massive-arabic-speech-corpus-masc | CC BY 4.0 (IEEE DataPort; one HF mirror wrongly tags CC BY-NC) | 1,000 h, 169 GB archive | mostly MSA, per-video dialect field | lm | **approved**, not fetched | low–medium: spoken GLF/IRQ text if the dialect labels hold | yes |
| daved-arabizi-lexicon | github.com/Daved-Andreh/arabizi (data/lexicon.json) | MIT (repo LICENSE) | ~620 words / 1,681 spellings | LEV, small GLF/EGY | reference (tried as rules) | **approved**, reference only | low: as rule pairs it cost LEV held-out −0.5 pt | yes |
| narabizi-ud | github.com/UniversalDependencies/UD_Maghrebi_Arabic_French-Arabizi | CC BY-SA 4.0 (LICENSE.txt) | 1.3k sentences | MAG (Algerian) | eval | **eval-only**; no Arabic script, so it cannot score our output | very low | yes |
| opensubtitles-frequencywords | github.com/hermitdave/FrequencyWords | repo MIT; Arabic lists derived from OpenSubtitles, CC BY-SA 4.0 downstream | 42 MB list | MSA + dialect mix | lm | **blocked** (CC BY-SA) | would help register, not allowed | yes |
| franco-arabic-transliterator | github.com/AMR-KELEG/Franco-Arabic-Transliterator | GPL-3.0 (repo LICENSE) | 6 MB lexicon + HFST rules | EGY | rules | **blocked** (GPL) | — | yes |
| iraqi-dialect-corpus-factlogic | hf.co/datasets/factlogic/iraqi-arabic-dialect-corpus-v2 | CC BY-NC 4.0 for the compilation; per-row: 97% YouTube/Telegram (not open), 23.5k FineWeb-2 rows, 243 CC BY rows | 1.0 M rows | IRQ | lm | **blocked**; the usable part is already in fineweb2 | — | yes |
| yazinsai/arabizi words.txt | github.com/yazinsai/arabizi | repo MIT; words.txt is FrequencyWords (CC BY-SA, says its README) | 0.8 MB | — | lm | blocked (same as above) | — | no |
| HPLT 2.0 cleaned | hf.co/datasets/HPLT/HPLT2.0_cleaned | CC0 for the packaging (card) | huge | `ara_Arab` only (no dialect configs) | lm | approved-eligible | low: same Common Crawl as FineWeb-2 and no dialect split | no |
| Darija-SFT-Mixture | hf.co/datasets/MBZUAI-Paris/Darija-SFT-Mixture | ODC-By wrapper over subsets under MADAR research, CC BY-SA, GFDL, "no license", CC BY-NC | 458k rows | MAG | lm | **blocked** as a whole | — | no |
| DarijaBridge | hf.co/datasets/M-A-D/DarijaBridge | Apache-2.0 on a community aggregate (sources not itemized) | 41.8 M tokens | MAG | lm | unverified provenance: treat as internal at most | medium if provenance is clean | no |
| dataflare / fr3on arabic-dialect-corpus | hf.co/datasets/dataflare/arabic-dialect-corpus | MIT; "aggregated from … transcribed media and public archives" | 211k rows | mixed | lm | **blocked** (re-licensing risk: sources not named) | — | no |
| Iraqi-Arabic-NLP-Toolkit-IANLP | hf.co/datasets/hussainhadi/Iraqi-Arabic-NLP-Toolkit-IANLP | CC BY 4.0 (README text) | essentially empty (179-row lexicon) | IRQ | — | not useful | — | no |
| AhmedSSabir/Gulf-Arabic-Tweets-2018-2020 | hf.co/datasets/AhmedSSabir/Gulf-Arabic-Tweets-2018-2020 | CC BY 4.0 set by the re-uploader; original source behind a bit.ly link, unverified | 100k–1M | GLF | lm | internal at most until the original license is known | medium for GLF if clean | no |
| ebubekr53/organic-*-arabic-dialect-dataset | hf.co/datasets/ebubekr53/organic-egyptian-arabic-dialect-dataset (and LEV/GLF/IRQ/MAG) | CC BY 4.0 (card) | 1k–10k rows each | all | lm | not used: user queries from a commercial app, consent not documented | low | no |
| Abdou/arabic-tashkeel-dataset | hf.co/datasets/Abdou/arabic-tashkeel-dataset | MIT wrapper over Tashkeela (conflicting), Shamela (unclear), GPT-4o-mini output | 1.46 M rows | MSA/Classical | diac | **blocked** (mixed) | — | no |
| AliOsm/arabic-text-diacritization | github.com/AliOsm/arabic-text-diacritization | repo MIT; data derived from Tashkeela | 55k lines | Classical | diac | inherits `tashkeela` (internal) | — | no |
| HeshamHaroon/arabic-msa-25k-saudi-male-tashkeel | hf.co/datasets/HeshamHaroon/arabic-msa-25k-saudi-male-tashkeel | CC BY 4.0 (card); text generated by GPT-4o-mini | 25k sentences | MSA | diac | owner-decision (synthetic-LLM policy, docs/04 §9) | low | no |
| CATT WikiNews diacritized test | github.com/abjadai/catt (benchmarking/) | repo Apache-2.0; WikiNews text is CC BY 2.5; the diacritization's license is not stated separately | ~300 KB | MSA | diac eval | eval-only candidate | low | no |
| MoazReda/franco | github.com/MoazReda/franco | repo MIT, but the data is scraped YouTube/Reddit comments | 1.6 MB | EGY Arabizi | — | **blocked** (third-party content) | — | no |
| novagiosAI/arabizi | github.com/novagiosAI/arabizi | Apache-2.0 | small function-word lists | MAG | reference | reference only | very low | no |
| Qamous | github.com/Qamous/Qamous | NOASSERTION | crowd dictionary site | EGY | — | unknown license | — | no |
| talafha-jordanian (re-check) | github.com/bashartalafha/Arabizi-Transliteration | still no LICENSE (checked 2026-12-03) | — | LEV | — | stays provisional | — | yes (unchanged) |

## 3. Ranked shortlist

1. **ufal-north-levantine + shami-corpus (LEV LM).** Both licenses are clearly compatible and both are measured
   (§4). They are the only conversational LEV text with a clean license, and North Levantine (Syrian/Lebanese) is
   the variety FineWeb-2's `apc` subset covers worst. Cost: a fetcher plus folding the files into `norm/lev`.
2. **VARabiziLex / VARabiziCues (eval, rules if licensed).** It is human, multi-speaker, and covers EGY, LEB and
   three MAG varieties, which fills our worst eval gap (EGY n=47). It is blocked only by the missing license; one
   email from the Owner, as with akhanafer, could fix that.
3. **akhanafer-levantine (status change only).** Nothing to rebuild; the next model's META will list it as
   approved, not provisional.
4. **AraDiCE (EGY/LEV, nc).** It is human post-edited dialect text, but in an exam and benchmark register. Try it
   after (1) with an LEV/EGY-only weight.
5. **MASC transcripts (CC BY).** Only worth it if a text-only extraction is cheap and the per-video dialect labels
   are usable for GLF/IRQ. Those two groups have the thinnest LM today (IRQ 3 M tokens).

## 4. Measurements

All builds use the rc2 inputs (`pipeline_data/out-rc2`: same rules, params, diacritics). Only the LEV counts
change. Rebuilding `out-rc2` with the current `build-data` reproduces rc2 byte for byte (SHA-256 `20c60ad0…63d0`),
and re-running the lexicon stage on the unchanged counts reproduces `out-rc2/{lexicon,bigrams,charlm}.tsv`
exactly. So every difference below comes from the added data.

Procedure for the "+LEV text" rows: the new text goes through `t3ap` `normalize.normalize_group` (the same code
FineWeb-2 text goes through). Its unigram and bigram counts (× weight) are added to `counts/lev.{uni,bi}.tsv` in a
copy of the counts. Then `lexicon.run()` runs on that copy, followed by
`t3a-cli build-data --in <out> --seed data/seed --mode release`. All outputs are under `pipeline_data/exp/` and
`target-research/`. `data/model.lock.toml` and `target/type3arabi-rc2.dat` were not touched.

Held-out: `t3a-cli eval pipeline_data/eval/*.test.tsv --data <dat> --dialect oracle --lenient` (test splits are
never used for training or tuning). Other sets: `t3a-cli eval data/eval/{regressions,smoke,everyday}.tsv --data <dat> --dialect oracle --lenient`.

| Build | Size | LEV top-1 / hit@5 (n=1971) | MAG (n=9251) | all (n=11289) | regressions | smoke top-1 / hit@5 | everyday top-1 / hit@5 |
|---|---|---|---|---|---|---|---|
| rc2 (baseline) | 59.15 MB | 65.1 / 90.8 | 47.1 / 76.3 | 50.4 / 78.9 | 11/11 | 85.5 / 97.9 | 80.4 / 94.9 |
| + shami ×1 | 59.18 MB | 65.5 / 91.0 | 47.0 / 76.2 | 50.3 / 78.8 | 11/11 | 85.5 / 97.9 | 80.4 / 94.9 |
| + shami ×3 | **60.45 MB** (over the 60 MB budget) | 65.9 / 91.2 | 47.0 / 76.2 | 50.4 / 78.9 | 11/11 | 86.4 / 97.9 | 81.6 / 94.9 |
| + shami ×5 | **60.63 MB** (over budget) | 66.0 / 91.3 | 46.9 / 76.2 | 50.4 / 78.8 | 11/11 | 86.8 / 97.9 | 81.0 / 94.9 |
| **+ shami + ufal ×1** | 59.20 MB | **65.7 / 91.0** | 47.0 / 76.2 | 50.4 / 78.8 | 11/11 | **86.4 / 97.9** | **81.0 / 94.9** |
| + shami + ufal ×2 | 59.31 MB | 65.7 / 90.9 | 47.0 / 76.2 | 50.4 / 78.8 | 11/11 | 86.4 / 97.9 | 81.0 / 94.9 |
| rc2 rules + daved-arabizi-lexicon pairs | 59.15 MB | 64.6 / 90.7 | 47.0 / 76.3 | 50.2 / 78.9 | 11/11 | 85.5 / 98.3 | 80.4 / 96.2 |
| + shami + ufal ×1, **rule floors** (§5, diagnostic) | 59.20 MB | 65.6 / 91.0 | 46.9 / 76.1 | 50.3 / 78.8 | 11/11 | **87.2 / 98.7** | **82.9 / 97.5** |

EGY (n=47) and MSA (n=20) do not change in any row. Weights above 1 inflate bigram counts past the `count ≥ 3`
cut and break the 60 MB file budget (docs/04 §10). Use ×1, or weight only the unigrams. The small MAG drop
(≈ 9 of 9,251 rows) comes from new LEV words taking places under the 600k lexicon cap.

"Rule floors" is a diagnostic, not a proposal to ship as is. It edits only the data file `rules.tsv`:
P(⁧ة⁩ | final e) ≥ 0.25 for `*`/LEV, P(⁧ذ⁩ | z) ≥ 0.05 for `*`/LEV, and P(⁧ج⁩ | ch) ≥ 0.25 for IRQ, renormalized. I
designed it from the everyday misses, so its everyday gain is optimistic. The held-out sets (Jordanian and
Lebanese-from-Khanafer LEV, MAG) are flat at −0.1. Smoke, which was written independently, still gains +0.8.

## 5. Everyday-word misses (rc2, `data/eval/everyday.tsv`, 158 rows)

rc2: top-1 80.4%, hit@5 94.9%, hit@50 99.4%. By dialect: `*` 88.0%, EGY 72.2%, LEV 50.0% (n=24), MAG 83.3%,
GLF 100%, IRQ 66.7% (n=3). **No lexicon gaps:** every expected answer is in the rc2 lexicon. The 31 misses fall
into these groups:

| Cause | Count | Examples (typed → got #1; expected) | Why |
|---|---|---|---|
| Trained rule collapsed: final `-e` → ⁧ة⁩ | 7 | `sene` → ⁧سن (سنة)⁩, `leile` → ⁧ليل⁩, `risale` → ⁧رسل⁩, `kilme` → ⁧كلم⁩, `khamse` → ⁧خمس⁩, `3ele`, `3afye` | EM on Talafha (Jordanian) learned P(⁧ي⁩ \| final e, LEV) = 0.90 and P(⁧ة⁩ \| final e) = 0.0026; the seed has 0.35. Jordanian writers spell ⁧ة⁩ as `-a`, while Lebanese and Syrian writers use `-e`. One "LEV" bucket cannot hold both. |
| Trained rule collapsed: `z` → ⁧ذ⁩ | 2 | `iza`, `eza` → ⁧ازا (إذا)⁩ | P(⁧ذ⁩ \| z) = 0.002 after EM. Note that ⁧ازا⁩ is a real dialect spelling, so this is partly a gold-spelling choice. |
| Missing rule: Iraqi `ch` → ⁧ج⁩ | 1 | `baachir` → ⁧بشر (باجر)⁩ | The seed has ch → ⁧چ⁩/⁧ش⁩ for IRQ but not ⁧ج⁩, which is how Iraqi ⁧چ⁩ is usually written; ⁧باجر⁩ is in the lexicon. |
| Emphatic typed as a plain letter | 5 | `tayyara` → ⁧تيرا⁩ (⁧طيارة⁩ not in top 5), `tab` → ⁧تاب⁩, `matar` → ⁧متر⁩, `fadi` → ⁧فادي⁩, `sura` → ⁧سرا⁩ | P(⁧ط⁩ \| t) = 0.15 and similar: right in general, but frequent short words win. Ranking, not data. |
| LM prefers a frequent MSA or short-vowel form | 13 | `mama` → ⁧مما⁩, `nhar` → ⁧نهر⁩, `b3eed` → ⁧بعد⁩, `fahem` → ⁧فهم⁩, `raje3` → ⁧رجع⁩, `shay` → ⁧شي⁩, `hay` → ⁧هي⁩, `intu` → ⁧انت⁩, `aw` → ⁧و⁩, `kelma` → ⁧كلما⁩, `da` → ⁧دا⁩, `3afak` → ⁧عفاك⁩, `masari` → ⁧مصري⁩ | Medial `a`/`ee` → ε (P = 0.60) is cheap, and the MSA-heavy unigram prior picks the more frequent short form. The user *typed* the vowel; the score barely rewards that. |
| Gold-spelling ambiguity (⁧ا⁩/⁧ى⁩, ⁧ض⁩/⁧د⁩) | 3 | `estana` → ⁧استنا⁩, `ba2a` → ⁧بقا⁩, `bardo` → ⁧بردو⁩ | Both spellings are common in dialect writing; arguably not errors. |

Also seen: many top-3 lists hold the same word twice after hamza or ⁧ة⁩/⁧ه⁩ folding (⁧`ازا · إزا`⁩, ⁧`كلمه · كلمه`⁩,
⁧`انت · أنت`⁩). Spelling variants crowd out real alternatives (⁧اذا⁩ never reaches the top 3 for `iza` in rc2).

The conversational LEV text fixed 1 top-1 miss (`masari`). The rule floors fixed 3 more at top-1 (`risale`,
`kilme`, `3afye`) and brought 4 more into the top 5 (`sene` → ⁧سنه⁩ #2, `khamse` → ⁧خمسه⁩ #3, `iza`/`eza` → ⁧اذا⁩ #3,
`baachir` → ⁧باجر⁩ #2). The remaining misses are ranking problems.

**Conclusion:** for "obvious" words, the bottleneck is the rule model and the scorer, not data volume. More
corpus text gives small, steady gains (+0.6 pt LEV). The bigger levers are engine and training changes (§6), which
belong to the main agent.

## 6. Recommended next steps

1. **Engine/training (main agent):** in `train-rules`, keep a floor tied to the seed (for example
   `P ≥ 0.25 · P_seed`) so one corpus's convention cannot erase another dialect's. Or split LEV conventions
   (Jordanian/Palestinian `-a` = ⁧ة⁩ vs Lebanese/Syrian `-e` = ⁧ة⁩) and let the dialect posterior choose. Add ⁧ج⁩ to the
   IRQ `ch` seed rows (data/seed/mappings.tsv). Re-measure with this report's table as the baseline.
2. **Scoring (main agent):** reward typed vowels. A typed medial `a`/`ee`/`ii`/`oo` should make the long-vowel
   spelling at least competitive (`mama`, `nhar`, `b3eed`, `fahem`). Also dedupe orthographic variants
   (hamza seat, ⁧ة⁩/⁧ه⁩) in the top 5 so a distinct word can take the slot.
3. **Data (cheap):** write fetchers for `shami-corpus` and `ufal-north-levantine` (raw → `norm/lev`, weight 1),
   rebuild with `--mode release`, re-tune on the dev splits, and add their numbers to STATUS.md.
4. **Owner:** ask Keleg et al. for a CC BY 4.0 license on VARabiziLex/VARabiziCues (EMNLP 2026 Findings). If
   granted, it becomes the first human EGY eval set and a source of Lebanese `-e` and Egyptian spellings.
5. **Native-speaker review** of `data/eval/everyday.tsv` (written by the agent, like smoke.tsv), especially the
   LEV, EGY and IRQ rows and the gold-spelling choices in §5.
6. Later: AraDiCE (EGY/LEV, nc) and MASC transcripts for GLF/IRQ; DarijaBridge only after its sources are
   itemized.

## 7. Not done / unverified

- Nothing was fetched for VARabizi, DarijaBridge, the Gulf tweets, AraDiCE or MASC.
- The Shami and UFAL files were fetched into `pipeline_data/raw/` (gitignored). The UFAL file came from the HF
  mirror FrancophonIA, which carries the same license as the LINDAT original (SHA-256 recorded in
  sources.toml). No pipeline fetcher exists yet.
- The NileChat Arabic side (already approved, CC BY-NC) as LM text was not examined: it is gated and needs the
  Owner's HF login.
- The numbers above are single runs. Params were not re-tuned for the new counts.
