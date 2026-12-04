//! `Engine` + `Session`: the public API of docs/03 §11.
//!
//! Current implementation = **seed-only mode** (M0/M1 bootstrap): candidates come from phrases, numbers,
//! laughter, article joiners and the unconstrained lattice (`oov`). M3 adds the lexicon trie, LM, context,
//! completions and the allocation-free incremental lattice behind the same API.

use crate::alphabet;
use crate::config::Config;
use crate::dialect::{self, Dialect, Posterior};
use crate::display::{self, AllahForm, TanweenStyle};
use crate::normalize::{InputChar, LatinBuffer};
use crate::oov::{self, Hyp};
use crate::params::EngineParams;
use crate::seed::{SeedTables, F_TANWEEN};
use crate::tashkeel::{self, HarakatMode};
use crate::user::{UserScorer, RAW_LATIN};

#[derive(Debug)]
pub enum EngineError {
    /// The lexicon engine (data file) lands in M3; until then use `Engine::seed_only`.
    LexiconNotImplemented,
    BadData(String),
}

pub enum EngineBackend {
    Seed(SeedTables),
    Data {
        view: t3a_data::DataView<'static>,
        seed: SeedTables,
    },
}

/// Immutable engine state shared by all sessions (Send + Sync).
pub struct Engine {
    backend: EngineBackend,
    params: EngineParams,
}

impl Engine {
    /// Engine over a compiled data file (docs/12).
    pub fn new(data: t3a_data::DataView<'static>) -> Result<Self, EngineError> {
        let mut seed = SeedTables::builtin();
        if let (Ok(chunks), Ok(rules)) = (data.chunks(), data.rules()) {
            seed.load_binary_rules(chunks, rules);
        }
        let mut params = EngineParams::default();
        if let Ok(parm_str) = data.parm() {
            params.merge_toml(parm_str);
        }
        Ok(Self {
            backend: EngineBackend::Data { view: data, seed },
            params,
        })
    }

    /// Construct engine from owned binary bytes. Leaks buffer to static.
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, EngineError> {
        let leaked: &'static [u8] = Box::leak(bytes.into_boxed_slice());
        let view =
            t3a_data::DataView::parse(leaked).map_err(|e| EngineError::BadData(e.to_string()))?;
        Self::new(view)
    }

    /// Bootstrap engine over the seed tables only (OOV path + specials).
    pub fn seed_only(seed: SeedTables) -> Self {
        Self {
            backend: EngineBackend::Seed(seed),
            params: EngineParams::default(),
        }
    }

    /// Seed-only engine over the seed files compiled into the binary.
    pub fn builtin() -> Self {
        Self::seed_only(SeedTables::builtin())
    }

    pub fn params(&self) -> &EngineParams {
        &self.params
    }

    /// Replace the engine parameters (offline tuning, docs/04 §7).
    pub fn set_params(&mut self, params: EngineParams) {
        self.params = params;
    }

    pub fn seed(&self) -> &SeedTables {
        match &self.backend {
            EngineBackend::Seed(s) => s,
            EngineBackend::Data { seed, .. } => seed,
        }
    }

    pub fn data(&self) -> Option<&t3a_data::DataView<'static>> {
        match &self.backend {
            EngineBackend::Seed(_) => None,
            EngineBackend::Data { view, .. } => Some(view),
        }
    }
}

/// The subset of `Config` the engine needs.
#[derive(Clone, Debug)]
pub struct EngineSettings {
    pub allah_form: AllahForm,
    pub tanween: TanweenStyle,
    pub hamza_relaxed: bool,
    pub eastern_numerals: bool,
    pub article_joining: bool,
    pub harakat: HarakatMode,
    pub sticky_last_choice: bool,
    /// `[dialect] profile` other than `auto`: the posterior is pinned to this dialect and no longer
    /// adapts (docs/03 §7, docs/13).
    pub fixed_dialect: Option<Dialect>,
    /// `[shortcuts]`: the user's letter and word shortcuts (docs/03 §6.7). Shared, so cloning the
    /// settings stays cheap.
    pub shortcuts: std::sync::Arc<crate::shortcuts::Shortcuts>,
}

impl Default for EngineSettings {
    fn default() -> Self {
        Self::from(&Config::default())
    }
}

impl From<&Config> for EngineSettings {
    fn from(c: &Config) -> Self {
        Self {
            allah_form: c.allah_form(),
            tanween: c.tanween(),
            hamza_relaxed: c.hamza == "relaxed",
            eastern_numerals: c.numerals == "eastern",
            article_joining: c.article_joining,
            harakat: c.harakat_mode(),
            sticky_last_choice: c.sticky_last_choice && c.learning_enabled,
            fixed_dialect: Dialect::parse(&c.dialect_profile),
            shortcuts: std::sync::Arc::new(crate::shortcuts::Shortcuts::build(
                &c.shortcut_presets,
                &c.shortcut_letters,
                &c.shortcut_words,
            )),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CandidateKind {
    Word,
    Completion,
    Oov,
    Phrase,
    Number,
    Custom,
    Joiner,
    Laughter,
    RawLatin,
}

#[derive(Clone, Debug)]
pub struct Candidate {
    /// What is inserted / displayed (display transforms applied).
    pub text: String,
    /// Base form (marks stripped) — identity for dedup, learning and eval.
    pub base: String,
    pub kind: CandidateKind,
    pub score: f32,
    pub(crate) hyp: Option<usize>,
    /// Lexicon word index (data file WREC) for Word/Completion candidates: lets a commit update the
    /// dialect posterior without searching the lexicon (keystroke path, R3).
    pub(crate) word: Option<u32>,
}

#[derive(Clone, Debug, Default)]
pub struct CandidateList {
    /// Ranked candidates; the raw-Latin candidate is always the last item.
    pub items: Vec<Candidate>,
    /// Normalized key of the buffer (phrase / user-model key).
    pub key: String,
    /// Exactly what was typed.
    pub raw: String,
}

impl CandidateList {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    pub fn len(&self) -> usize {
        self.items.len()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommitHow {
    /// Space or mouse click: trailing space unless the candidate is a joiner.
    Space,
    /// Enter: no trailing space.
    Enter,
    /// Punctuation key: no trailing space (the front-end inserts the punctuation).
    Punctuation,
    /// Ctrl+Enter: insert with harakat derived from the typed vowels.
    WithHarakat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trailing {
    Space,
    None,
}

/// Result of a commit. The front-end inserts `text` (+ trailing) and, if `learnable`, records
/// `(key, base, rank)` in the user store.
#[derive(Clone, Debug)]
pub struct Commit {
    pub text: String,
    pub trailing: Trailing,
    pub key: String,
    pub base: String,
    /// The candidate as it was listed (marks kept, before `WithHarakat`): what learning remembers.
    pub shown: String,
    pub rank: usize,
    pub kind: CandidateKind,
    pub learnable: bool,
}

pub struct Session<'e> {
    engine: &'e Engine,
    settings: EngineSettings,
    buf: LatinBuffer,
    list: CandidateList,
    hyps: Vec<Hyp>,
    pi: Posterior,
    context: Vec<String>,
    lattice: crate::search::TrieLattice,
}

const JOINER_ARTICLE: [&str; 4] = ["el", "al", "il", "l"];
const JOINER_CONJ: [&str; 3] = ["w", "wa", "we"];

impl<'e> Session<'e> {
    pub fn new(engine: &'e Engine, settings: EngineSettings) -> Self {
        let pi = settings
            .fixed_dialect
            .map_or(dialect::DEFAULT_PRIOR, dialect::fixed_profile);
        Self {
            engine,
            settings,
            buf: LatinBuffer::new(),
            list: CandidateList::default(),
            hyps: Vec::new(),
            pi,
            context: Vec::new(),
            lattice: crate::search::TrieLattice::new(),
        }
    }

    pub fn settings(&self) -> &EngineSettings {
        &self.settings
    }

    pub fn set_settings(&mut self, s: EngineSettings) {
        if s.fixed_dialect != self.settings.fixed_dialect {
            self.pi = s
                .fixed_dialect
                .map_or(dialect::DEFAULT_PRIOR, dialect::fixed_profile);
        }
        self.settings = s;
    }

    /// Previous words (nearest last), used by the context bigram in M3.
    pub fn set_context(&mut self, prev_words: &[&str]) {
        self.context = prev_words.iter().map(|w| w.to_string()).collect();
    }

    pub fn set_dialect(&mut self, pi: Posterior) {
        self.pi = pi;
    }

    pub fn dialect(&self) -> Posterior {
        self.pi
    }

    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    /// Append a typed character. If the character cannot be part of a token the list is unchanged
    /// (the front-end treats it as punctuation).
    pub fn push(&mut self, c: InputChar, user: &dyn UserScorer) -> &CandidateList {
        if self.buf.syms().len() < self.engine.params.max_buffer && self.buf.push(c) {
            self.rebuild(user);
        }
        &self.list
    }

    /// Remove the last character; `None` when the buffer became empty.
    pub fn pop(&mut self, user: &dyn UserScorer) -> Option<&CandidateList> {
        self.buf.pop();
        if self.buf.is_empty() {
            self.reset();
            return None;
        }
        self.rebuild(user);
        Some(&self.list)
    }

    /// Re-open a committed word from its Latin buffer (re-edit, docs/02 §12.2).
    pub fn restore(&mut self, latin: &str, user: &dyn UserScorer) -> &CandidateList {
        self.buf.set(latin);
        self.rebuild(user);
        &self.list
    }

    pub fn reset(&mut self) {
        self.buf.clear();
        self.list = CandidateList::default();
        self.hyps.clear();
        self.lattice.clear();
    }

    pub fn candidates(&self) -> &CandidateList {
        &self.list
    }

    /// Commit candidate `index` and reset the session.
    pub fn commit(&mut self, index: usize, how: CommitHow) -> Commit {
        let index = index.min(self.list.items.len().saturating_sub(1));
        let Some(c) = self.list.items.get(index).cloned() else {
            let raw = self.buf.raw();
            self.reset();
            return Commit {
                text: raw.clone(),
                trailing: Trailing::None,
                key: String::new(),
                base: raw.clone(),
                shown: raw,
                rank: 0,
                kind: CandidateKind::RawLatin,
                learnable: false,
            };
        };
        let mut text = c.text.clone();
        if how == CommitHow::WithHarakat {
            if let Some(v) = self.vowel_harakat(index) {
                text = v;
            }
        }
        let trailing = match (how, c.kind) {
            (_, CandidateKind::Joiner) => Trailing::None,
            (CommitHow::Space, _) => Trailing::Space,
            _ => Trailing::None,
        };
        let (base, shown) = if c.kind == CandidateKind::RawLatin {
            (RAW_LATIN.to_string(), RAW_LATIN.to_string())
        } else {
            (c.base.clone(), c.text.clone())
        };
        let learnable = !matches!(
            c.kind,
            CandidateKind::Number | CandidateKind::Laughter | CandidateKind::Joiner
        );

        // Update dialect posterior if committing a lexicon word (docs/03 §7.2), unless the user
        // chose a fixed dialect profile.
        // O(1): the candidate carries its lexicon index (a lexicon scan here cost up to 40 ms).
        if self.settings.fixed_dialect.is_none() {
            let rec = c.word.and_then(|i| {
                let words = self.engine.data()?.words().ok()?;
                words.get(i as usize).copied()
            });
            if let Some(w_rec) = rec {
                crate::search::update_dialect_posterior(
                    &mut self.pi,
                    w_rec.q,
                    self.engine.params.dialect_eta,
                    self.engine.params.unseen_dialect_lp,
                    self.engine.params.dialect_floor,
                );
            }
        }

        let commit = Commit {
            text,
            trailing,
            key: self.list.key.clone(),
            base,
            shown,
            rank: index,
            kind: c.kind,
            learnable,
        };
        self.reset();
        commit
    }

    /// Tashkeel quick picks for candidate `index` (docs/03 §10.5).
    pub fn vocalizations(&self, index: usize) -> Vec<String> {
        let Some(c) = self.list.items.get(index) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if let Some(v) = self.vowel_harakat(index) {
            if v != c.base {
                out.push(v);
            }
        }
        if let Some(data) = self.engine.data() {
            if let (Ok(words), Ok(Some(diac_view))) = (data.words(), data.diacritics()) {
                if let Some(w_idx) = words.iter().position(|w| {
                    data.string(w.surface)
                        .map(crate::arabic::strip_marks)
                        .as_deref()
                        == Ok(&c.base)
                }) {
                    let w_rec = &words[w_idx];
                    if w_rec.diac > 0 {
                        let variants = diac_view.variants_for((w_rec.diac - 1) as usize);
                        for v in variants {
                            if let Ok(v_str) = data.string(v.s) {
                                let v_s = v_str.to_string();
                                if !out.contains(&v_s) {
                                    out.push(v_s);
                                }
                            }
                        }
                    }
                }
            }
        }
        out
    }

    /// "Harakat from your vowels" for candidate `index` (docs/03 §10.6).
    pub fn vowel_harakat(&self, index: usize) -> Option<String> {
        let c = self.list.items.get(index)?;
        let h = self.hyps.get(c.hyp?)?;
        let d = dialect::argmax(&self.pi);
        let v = tashkeel::vowel_harakat(
            &h.steps,
            self.engine.seed(),
            d,
            self.settings.harakat,
            self.settings.tanween,
        )?;
        Some(display::style_sacred(&v, self.settings.allah_form))
    }

    /// Human-readable alignment and scores (for `t3a-cli explain`).
    pub fn explain(&self, index: usize) -> String {
        let Some(c) = self.list.items.get(index) else {
            return String::from("(no candidate)");
        };
        let mut s = format!("{} [{:?}] score={:.3}", c.text, c.kind, c.score);
        if let Some(h) = c.hyp.and_then(|i| self.hyps.get(i)) {
            let parts: Vec<String> = h
                .steps
                .iter()
                .map(|st| {
                    let l: String = st
                        .latin
                        .iter()
                        .map(|&ch| crate::normalize::symbol_display(ch))
                        .collect();
                    let a = if st.arabic.is_empty() {
                        "ε".to_string()
                    } else {
                        alphabet::decode(&st.arabic)
                    };
                    format!("{l}→{a}")
                })
                .collect();
            s.push_str(&format!("  align: {}", parts.join(" | ")));
        }
        s
    }

    fn rebuild(&mut self, user: &dyn UserScorer) {
        let p = &self.engine.params;
        let key = self.buf.key();
        let raw = self.buf.raw();
        let mut items: Vec<Candidate> = Vec::new();
        self.hyps.clear();

        let push = |items: &mut Vec<Candidate>, text: String, kind, score, hyp| {
            let base = crate::arabic::strip_marks(&text);
            items.push(Candidate {
                word: None,
                text,
                base,
                kind,
                score,
                hyp,
            });
        };

        // 1. Numbers (docs/03 §6.1)
        let digits_only = raw.chars().all(|c| c.is_ascii_digit());
        if self.buf.is_number() {
            push(
                &mut items,
                display::numerals(&raw, self.settings.eastern_numerals),
                CandidateKind::Number,
                f32::MAX,
                None,
            );
        }
        let arabizi_allowed = !(self.buf.is_number() && (raw.chars().count() >= 2 || !digits_only));

        if arabizi_allowed {
            // 1a. The user's word shortcuts come first (docs/03 §6.7).
            let shortcuts = std::sync::Arc::clone(&self.settings.shortcuts);
            for text in shortcuts.words_for(&raw) {
                push(
                    &mut items,
                    text.to_string(),
                    CandidateKind::Phrase,
                    f32::MAX,
                    None,
                );
            }
            // 2. Laughter (docs/03 §6.3)
            let lower = raw.to_lowercase();
            let h = lower.chars().filter(|&c| c == 'h').count();
            if h >= 3
                && lower.starts_with('h')
                && lower.chars().all(|c| matches!(c, 'h' | 'a' | 'e'))
            {
                push(
                    &mut items,
                    "ه".repeat(h.min(8)),
                    CandidateKind::Laughter,
                    f32::MAX,
                    None,
                );
            }
            // 3. Joiners (docs/03 §6.4)
            if self.settings.article_joining {
                if JOINER_ARTICLE.contains(&key.as_str()) {
                    push(
                        &mut items,
                        "ال".to_string(),
                        CandidateKind::Joiner,
                        f32::MAX,
                        None,
                    );
                } else if JOINER_CONJ.contains(&key.as_str()) {
                    push(
                        &mut items,
                        "و".to_string(),
                        CandidateKind::Joiner,
                        f32::MAX,
                        None,
                    );
                }
            }
            // 4. Lattice readings: trie search if data is present, else seed OOV
            let scored = if let Some(data) = self.engine.data() {
                let query = crate::search::SearchQuery {
                    data,
                    seed: self.engine.seed(),
                    params: p,
                    settings: &self.settings,
                    pi: &self.pi,
                    syms: self.buf.syms(),
                    prev_words: &self.context,
                    user,
                    key: &key,
                    initial_emph: self.buf.initial_emphatic(),
                };
                let res = crate::search::search_trie(&mut self.lattice, &query);
                self.hyps = res.hyps;
                res.candidates
            } else {
                self.hyps = oov::search(
                    self.engine.seed(),
                    p,
                    &self.pi,
                    self.buf.syms(),
                    p.k_oov_seed_only,
                    None,
                    oov::Typing {
                        initial_emph: self.buf.initial_emphatic(),
                        shortcuts: &self.settings.shortcuts,
                    },
                );
                let mut s: Vec<Candidate> = self
                    .hyps
                    .iter()
                    .enumerate()
                    .map(|(i, h)| {
                        let base = alphabet::decode(&h.letters);
                        let tanween = h.steps.last().is_some_and(|st| st.flags & F_TANWEEN != 0);
                        let text = if tanween {
                            display::add_tanween_fath(&base, self.settings.tanween)
                        } else {
                            base.clone()
                        };
                        let score = p.lambda_tm * h.score + p.lambda_usr * user.usr(&key, &base);
                        Candidate {
                            word: None,
                            text,
                            base,
                            kind: CandidateKind::Oov,
                            score,
                            hyp: Some(i),
                        }
                    })
                    .collect();
                s.sort_by(|a, b| b.score.total_cmp(&a.score));
                s
            };

            // 5. Phrases (docs/03 §6.2)
            let mut phrases: Vec<(String, bool)> = self
                .engine
                .seed()
                .phrases_for(&key, &self.pi)
                .map(|ph| (ph.output.clone(), ph.default))
                .collect();
            if let Some(data) = self.engine.data() {
                if let Ok(ph_entries) = data.phrases() {
                    for ph in ph_entries {
                        if let (Ok(ph_key), Ok(ph_out)) = (data.string(ph.key), data.string(ph.out))
                        {
                            if ph_key == key
                                && (ph.dialect_mask & (1 << dialect::argmax(&self.pi).index())) != 0
                            {
                                let default = (ph.flags & 1) != 0;
                                if !phrases.iter().any(|(o, _)| o == ph_out) {
                                    phrases.push((ph_out.to_string(), default));
                                }
                            }
                        }
                    }
                }
            }
            for (out, _) in phrases.iter().filter(|(_, d)| *d) {
                push(
                    &mut items,
                    out.clone(),
                    CandidateKind::Phrase,
                    f32::MAX,
                    None,
                );
            }
            let mut rest = scored;
            let mut late: Vec<Candidate> = phrases
                .iter()
                .filter(|(_, d)| !*d)
                .map(|(o, _)| Candidate {
                    word: None,
                    text: o.clone(),
                    base: o.clone(),
                    kind: CandidateKind::Phrase,
                    score: 0.0,
                    hyp: None,
                })
                .collect();
            if !late.is_empty() {
                let at = if items.is_empty() {
                    1.min(rest.len())
                } else {
                    0
                };
                for (k, c) in late.drain(..).enumerate() {
                    rest.insert((at + k).min(rest.len()), c);
                }
            }
            items.extend(rest);
        }

        // 6. Display transforms: sacred styling (+ plain alternative), hamza style.
        let mut styled: Vec<Candidate> = Vec::with_capacity(items.len() + 2);
        for c in items {
            if display::contains_sacred(&c.base) && self.settings.allah_form != AllahForm::Plain {
                let mut s = c.clone();
                s.text = display::style_sacred(&c.text, self.settings.allah_form);
                styled.push(s);
                let mut plain = c;
                plain.text = plain.base.clone();
                styled.push(plain);
            } else {
                styled.push(c);
            }
        }
        if self.settings.hamza_relaxed {
            for c in &mut styled {
                c.text = display::relax_hamza(&c.text);
                c.base = display::relax_hamza(&c.base);
            }
        }
        // 7. Dedup by displayed text.
        let mut seen = std::collections::HashSet::new();
        styled.retain(|c| seen.insert(c.text.clone()));

        // 8. Sticky last choice (docs/03 §8 step 4); numbers stay first.
        let pinned_number = styled
            .first()
            .is_some_and(|c| c.kind == CandidateKind::Number);
        let mut raw_first = false;
        if self.settings.sticky_last_choice && !pinned_number {
            if let Some(w) = user.sticky(&key).filter(|w| !w.is_empty()) {
                if w == RAW_LATIN {
                    raw_first = true;
                } else if let Some(pos) = styled.iter().position(|c| c.text == w).or_else(|| {
                    // Learned before 2026-12 (base forms only) or not listed with these marks.
                    let b = crate::arabic::strip_marks(&w);
                    styled.iter().position(|c| c.base == b)
                }) {
                    let c = styled.remove(pos);
                    styled.insert(0, c);
                } else {
                    styled.insert(
                        0,
                        Candidate {
                            word: None,
                            text: w.clone(),
                            base: crate::arabic::strip_marks(&w),
                            kind: CandidateKind::Custom,
                            score: f32::MAX,
                            hyp: None,
                        },
                    );
                }
            }
        }
        styled.truncate(p.max_candidates.saturating_sub(1));
        let raw_c = Candidate {
            word: None,
            text: raw.clone(),
            base: raw.clone(),
            kind: CandidateKind::RawLatin,
            score: f32::MIN,
            hyp: None,
        };
        if raw_first {
            styled.insert(0, raw_c);
        } else {
            styled.push(raw_c);
        }
        self.list = CandidateList {
            items: styled,
            key,
            raw,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dialect::fixed_profile;
    use crate::user::{MemoryUser, NoUser};

    fn type_word(s: &mut Session, w: &str, u: &dyn UserScorer) {
        for ch in w.chars() {
            s.push(InputChar::new(ch), u);
        }
    }

    fn texts(l: &CandidateList) -> Vec<String> {
        l.items.iter().map(|c| c.text.clone()).collect()
    }

    #[test]
    fn dialect_profile_setting_pins_the_posterior() {
        // Regression (2026-09-24): `[dialect] profile` was parsed but never reached the engine.
        let e = Engine::builtin();
        let mut c = Config::default();
        assert_eq!(
            Session::new(&e, EngineSettings::from(&c)).dialect(),
            dialect::DEFAULT_PRIOR
        );
        c.dialect_profile = "MAG".into();
        let mut s = Session::new(&e, EngineSettings::from(&c));
        assert_eq!(s.dialect(), fixed_profile(Dialect::Mag));
        c.dialect_profile = "auto".into();
        s.set_settings(EngineSettings::from(&c));
        assert_eq!(s.dialect(), dialect::DEFAULT_PRIOR);
    }

    #[test]
    fn raw_latin_is_always_last_and_exact() {
        let e = Engine::builtin();
        let mut s = Session::new(&e, EngineSettings::default());
        type_word(&mut s, "Mar7aba", &NoUser);
        let l = s.candidates();
        let last = l.items.last().unwrap();
        assert_eq!(last.kind, CandidateKind::RawLatin);
        assert_eq!(last.text, "Mar7aba");
        assert_eq!(l.items[0].text, "مرحبا");
    }

    #[test]
    fn allah_is_styled_and_plain_offered() {
        let e = Engine::builtin();
        let mut s = Session::new(&e, EngineSettings::default());
        type_word(&mut s, "inshallah", &NoUser);
        let t = texts(s.candidates());
        assert_eq!(t[0], "إن شاء اللّه");
        assert_eq!(t[1], "إن شاء الله");
    }

    #[test]
    fn numbers_first_and_exclusive() {
        let e = Engine::builtin();
        let mut s = Session::new(&e, EngineSettings::default());
        type_word(&mut s, "2026", &NoUser);
        let l = s.candidates();
        assert_eq!(l.items[0].kind, CandidateKind::Number);
        assert_eq!(l.items.len(), 2); // number + raw Latin
    }

    #[test]
    fn article_joiner_has_no_trailing_space() {
        let e = Engine::builtin();
        let mut s = Session::new(&e, EngineSettings::default());
        type_word(&mut s, "el", &NoUser);
        let c = s.commit(0, CommitHow::Space);
        assert_eq!(c.text, "ال");
        assert_eq!(c.trailing, Trailing::None);
        assert!(s.is_empty());
    }

    #[test]
    fn push_pop_symmetry() {
        let e = Engine::builtin();
        let mut s = Session::new(&e, EngineSettings::default());
        type_word(&mut s, "7abib", &NoUser);
        let before = texts(s.candidates());
        s.push(InputChar::new('i'), &NoUser);
        s.pop(&NoUser);
        assert_eq!(texts(s.candidates()), before);
        for _ in 0..5 {
            s.pop(&NoUser);
        }
        assert!(s.is_empty());
    }

    #[test]
    fn sticky_choice_wins_next_time() {
        let e = Engine::builtin();
        let mut u = MemoryUser::new();
        let mut s = Session::new(&e, EngineSettings::default());
        s.set_dialect(fixed_profile(Dialect::Lev));
        type_word(&mut s, "hala2", &u);
        let l = s.candidates().clone();
        let idx = 2.min(l.len() - 2);
        let want = l.items[idx].base.clone();
        let c = s.commit(idx, CommitHow::Space);
        u.record(&c.key, &c.base, c.rank, true, Some(&l.items[0].base));
        type_word(&mut s, "hala2", &u);
        assert_eq!(s.candidates().items[0].base, want);
    }

    /// Bug 2026-12 (Owner: "the last choice is not always respected"). (1) Choosing the plain
    /// الله over the styled اللّه came back as اللّه (sticky matched base forms). (2) A choice for
    /// `3'ali` was pinned on `3ali` (the key dropped apostrophes).
    #[test]
    fn sticky_respects_marks_and_apostrophes() {
        let e = Engine::builtin();
        let mut u = MemoryUser::new();
        let mut s = Session::new(&e, EngineSettings::default());
        s.set_dialect(fixed_profile(Dialect::Lev));
        type_word(&mut s, "allah", &u);
        let l = s.candidates().clone();
        // U+0627 U+0644 U+0644 U+0647 (plain), listed after the styled U+0651 form
        let plain = l.items.iter().position(|c| c.text == "الله").unwrap();
        assert!(plain > 0, "{:?}", texts(&l));
        let top = l.items[0].text.clone();
        let c = s.commit(plain, CommitHow::Space);
        assert_eq!(c.shown, "الله");
        u.record(&c.key, &c.shown, c.rank, true, Some(&top));
        type_word(&mut s, "allah", &u);
        assert_eq!(s.candidates().items[0].text, "الله");
        s.reset();

        type_word(&mut s, "3'ali", &u);
        let l = s.candidates().clone();
        let pick = l.len() - 2; // a non-default choice
        let c = s.commit(pick, CommitHow::Space);
        u.record(&c.key, &c.shown, c.rank, true, Some(&l.items[0].text));
        type_word(&mut s, "3ali", &NoUser);
        let fresh = s.candidates().items[0].text.clone();
        s.reset();
        type_word(&mut s, "3ali", &u);
        assert_eq!(
            s.candidates().items[0].text,
            fresh,
            "3'ali learning leaked to 3ali"
        );
        s.reset();
        type_word(&mut s, "3'ali", &u);
        assert_eq!(s.candidates().items[0].text, c.shown);
    }

    /// User feedback 2026-12 (Oscar): `7'`, `d'` and a capital `D` did not lead with خ / ض
    /// (docs/03 §3 step 2a, §4.6). Seed-only engine: the readings come from the rules alone.
    #[test]
    fn apostrophe_and_capital_emphatics_lead() {
        let e = Engine::builtin();
        let mut s = Session::new(&e, EngineSettings::default());
        s.set_dialect(fixed_profile(Dialect::Lev));
        for (latin, want) in [
            ("7'", "خ"), // U+062E
            ("3'", "غ"), // U+063A
            ("6'", "ظ"), // U+0638
            ("9'", "ض"), // U+0636
            ("d'", "ض"), // U+0636
            ("k'", "خ"), // U+062E
            ("g'", "غ"), // U+063A
            ("7’", "خ"), // typographic apostrophe folds to '
            ("D", "ض"),  // U+0636
            ("T", "ط"),  // U+0637
            ("S", "ص"),  // U+0635
            ("H", "ح"),  // U+062D
            ("Z", "ظ"),  // U+0638
        ] {
            s.reset();
            type_word(&mut s, latin, &NoUser);
            let l = s.candidates();
            assert_eq!(l.items[0].base, want, "{latin}: {:?}", texts(l));
        }
        // An apostrophe after a digit is never a hamza: no reading splits `7'` into ح + ء.
        s.reset();
        type_word(&mut s, "7'alas", &NoUser);
        let l = s.candidates();
        assert!(l.items[0].base.starts_with('خ'), "{:?}", texts(l));
        assert!(l
            .items
            .iter()
            .all(|c| c.kind == CandidateKind::RawLatin || !c.base.starts_with('ح')));
        // A sentence-case digraph stays a digraph; all caps stays plain.
        s.reset();
        type_word(&mut s, "Sh", &NoUser);
        assert_eq!(s.candidates().items[0].base, "ش");
        s.reset();
        type_word(&mut s, "SD", &NoUser);
        assert_eq!(s.candidates().items[0].base, "سد");
    }

    /// Stress (2026-12): every token of length ≤ 3 over the letters, digits, capitals and
    /// apostrophes that carry special meaning never panics, always offers the raw Latin, never
    /// leaks an apostrophe into Arabic, and gives the same list after Backspace-to-empty + retype.
    #[test]
    fn special_symbol_combinations_never_break() {
        let e = Engine::builtin();
        let mut s = Session::new(&e, EngineSettings::default());
        let alphabet: Vec<char> = "adhtszkgy23679'DTSZH’".chars().collect();
        let mut tokens: Vec<String> = Vec::new();
        for &a in &alphabet {
            tokens.push(a.to_string());
            for &b in &alphabet {
                tokens.push(format!("{a}{b}"));
                for &c in &alphabet {
                    tokens.push(format!("{a}{b}{c}"));
                }
            }
        }
        for t in &tokens {
            s.reset();
            type_word(&mut s, t, &NoUser);
            let l = s.candidates().clone();
            assert!(!l.is_empty(), "{t}");
            assert!(l.items.iter().any(|c| c.kind == CandidateKind::RawLatin));
            assert!(l.len() <= e.params().max_candidates);
            for c in &l.items {
                if c.kind != CandidateKind::RawLatin {
                    assert!(c.score.is_finite(), "{t}: {c:?}");
                    assert!(!c.base.contains(['\'', '’']), "{t}: {c:?}");
                }
            }
            for _ in t.chars() {
                s.pop(&NoUser);
            }
            assert!(s.is_empty(), "{t}");
            type_word(&mut s, t, &NoUser);
            assert_eq!(s.candidates().items[0].text, l.items[0].text, "{t}");
        }
    }

    fn with_shortcuts(presets: &[&str], letters: &[&str], words: &[&str]) -> EngineSettings {
        let c = Config {
            shortcut_presets: presets.iter().map(|s| s.to_string()).collect(),
            shortcut_letters: letters.iter().map(|s| s.to_string()).collect(),
            shortcut_words: words.iter().map(|s| s.to_string()).collect(),
            ..Config::default()
        };
        EngineSettings::from(&c)
    }

    /// Custom typing shortcuts (docs/03 §6.7): a letter shortcut replaces the engine's readings of
    /// that combination everywhere in a word, digits and capitals included.
    #[test]
    fn letter_shortcuts_replace_the_engine_reading() {
        let e = Engine::builtin();
        let mut s = Session::new(&e, EngineSettings::default());
        type_word(&mut s, "xaled", &NoUser);
        assert!(!s.candidates().items[0].base.starts_with('خ')); // U+062E: not by default
        s.reset();

        s.set_settings(with_shortcuts(&[], &["x=خ", "8=غ", "D=ظ"], &[])); // U+062E U+063A U+0638
        for (typed, first) in [("xaled", 'خ'), ("8ali", 'غ'), ("Dalam", 'ظ')] {
            s.reset();
            type_word(&mut s, typed, &NoUser);
            let l = s.candidates().clone();
            assert!(
                l.items[0].base.starts_with(first),
                "{typed}: {:?}",
                texts(&l)
            );
        }
        // Mid-word too, and the engine's own x = كس (U+0643 U+0633) is gone.
        s.reset();
        type_word(&mut s, "ma5x", &NoUser);
        let l = s.candidates().clone();
        assert!(l.items[0].base.ends_with('خ'), "{:?}", texts(&l));
        assert!(
            l.items.iter().all(|c| !c.base.contains("كس")),
            "{:?}",
            texts(&l)
        );
        // A doubled shortcut letter can be the shadda reading: `xx` = خّ (U+062E U+0651).
        s.reset();
        type_word(&mut s, "maxxa", &NoUser);
        assert!(
            s.candidates()
                .items
                .iter()
                .any(|c| c.base == "مخا" || c.base == "مخة"),
            "{:?}",
            texts(s.candidates())
        );
        // Presets: g = ق (U+0642) for Gulf writers.
        s.set_settings(with_shortcuts(&["g-qaf"], &[], &[]));
        s.reset();
        type_word(&mut s, "galb", &NoUser);
        assert_eq!(s.candidates().items[0].base, "قلب"); // U+0642 U+0644 U+0628
    }

    /// Every letter preset gives its letters in its examples (Settings shows them). Seed-only: no
    /// lexicon ranks the readings, so the exact example spelling is checked against the trained model
    /// (STATUS evidence); here the preset's letter must be in the top reading.
    #[test]
    fn preset_examples_use_the_preset_letters() {
        let e = Engine::builtin();
        for p in crate::shortcuts::PRESETS
            .iter()
            .filter(|p| !p.letters.is_empty())
        {
            let mut s = Session::new(&e, with_shortcuts(&[p.id], &[], &[]));
            assert!(!p.examples.is_empty(), "{}", p.id);
            for (typed, want) in p.examples {
                s.reset();
                type_word(&mut s, typed, &NoUser);
                let top = s.candidates().items[0].base.clone();
                assert!(
                    p.letters
                        .iter()
                        .any(|(_, a)| top.contains(a) && want.contains(a)),
                    "{}: {typed} → {top}",
                    p.id
                );
            }
        }
    }

    /// Word shortcuts lead, match whatever the case, and the user's last choice still wins.
    #[test]
    fn word_shortcuts_lead_and_learning_still_wins() {
        let e = Engine::builtin();
        let mut u = MemoryUser::new();
        let mut s = Session::new(&e, with_shortcuts(&["greetings"], &[], &["ya5=يا أخي"]));
        for typed in ["sbkh", "SBKH", "Sbkh"] {
            s.reset();
            type_word(&mut s, typed, &u);
            assert_eq!(s.candidates().items[0].text, "صباح الخير", "{typed}");
        }
        s.reset();
        type_word(&mut s, "ya5", &u);
        assert_eq!(s.candidates().items[0].text, "يا أخي");
        assert_eq!(s.candidates().items[0].kind, CandidateKind::Phrase);
        // Pick something else: the next time it comes first (sticky last choice).
        let l = s.candidates().clone();
        let c = s.commit(1, CommitHow::Space);
        assert!(c.learnable);
        u.record(&c.key, &c.shown, c.rank, true, Some(&l.items[0].text));
        type_word(&mut s, "ya5", &u);
        assert_eq!(s.candidates().items[0].text, l.items[1].text);
        // Numbers stay numbers; a prefix is not the shortcut.
        s.reset();
        type_word(&mut s, "sbk", &NoUser);
        assert_ne!(s.candidates().items[0].text, "صباح الخير");
    }

    /// Every word of every word preset leads (Owner 2026-12-04: `msk` → مساء الخير looked broken; it
    /// was an unsaved Settings switch), also with all word presets and some own shortcuts on together.
    #[test]
    fn every_preset_word_leads() {
        let e = Engine::builtin();
        let ids: Vec<&str> = crate::shortcuts::PRESETS
            .iter()
            .filter(|p| !p.words.is_empty())
            .map(|p| p.id)
            .collect();
        assert!(ids.len() >= 2);
        let own = [
            "mbrk=مبروك",      // U+0645 U+0628 U+0631 U+0648 U+0643
            "ysl=يسلمو إيديك", // own phrase with a space
            "nshlh=إن شاء الله",
        ];
        for settings in [
            with_shortcuts(&ids, &[], &[]),
            with_shortcuts(&ids, &["x=خ"], &own),
        ] {
            let mut s = Session::new(&e, settings);
            for p in crate::shortcuts::PRESETS
                .iter()
                .filter(|p| !p.words.is_empty())
            {
                for (typed, want) in p.words {
                    s.reset();
                    type_word(&mut s, typed, &NoUser);
                    // The Allah form setting may add its shadda (صلى اللّه عليه وسلم): compare letters.
                    let top = crate::arabic::strip_marks(&s.candidates().items[0].text);
                    assert_eq!(&top, want, "{}: {typed}", p.id);
                }
            }
        }
        let mut s = Session::new(&e, with_shortcuts(&ids, &["x=خ"], &own));
        for entry in own {
            let (typed, want) = entry.split_once('=').unwrap();
            s.reset();
            type_word(&mut s, typed, &NoUser);
            let top = crate::arabic::strip_marks(&s.candidates().items[0].text);
            assert_eq!(top, want, "{typed}");
        }
    }

    /// Stress (docs/08): every preset on, every short combination of the special symbols — the list is
    /// never empty, never broken, and Backspace/retype gives the same list.
    #[test]
    fn shortcuts_never_break_special_combinations() {
        let e = Engine::builtin();
        let all: Vec<&str> = crate::shortcuts::PRESETS.iter().map(|p| p.id).collect();
        let settings = with_shortcuts(&all, &["'=ء", "7'=ه", "dd=ض", "kh=ك"], &["s3=سلام"]);
        let mut s = Session::new(&e, settings);
        let alphabet: Vec<char> = "adhgxp48'7D".chars().collect();
        let mut tokens: Vec<String> = Vec::new();
        for &a in &alphabet {
            for &b in &alphabet {
                for &c in &alphabet {
                    tokens.push(format!("{a}{b}{c}"));
                }
            }
        }
        for t in &tokens {
            s.reset();
            type_word(&mut s, t, &NoUser);
            let l = s.candidates().clone();
            assert!(!l.is_empty(), "{t}");
            assert!(l.len() <= e.params().max_candidates);
            for c in &l.items {
                if c.kind != CandidateKind::RawLatin {
                    assert!(c.score.is_finite() || c.score == f32::MAX, "{t}: {c:?}");
                    assert!(!c.base.contains(['\'', '’']), "{t}: {c:?}");
                }
            }
            for _ in t.chars() {
                s.pop(&NoUser);
            }
            type_word(&mut s, t, &NoUser);
            assert_eq!(s.candidates().items[0].text, l.items[0].text, "{t}");
        }
    }

    /// Regression: an empty sticky word (from a corrupted store) must never become a candidate.
    #[test]
    fn empty_sticky_word_is_ignored() {
        struct EmptySticky;
        impl UserScorer for EmptySticky {
            fn usr(&self, _: &str, _: &str) -> f32 {
                0.0
            }
            fn sticky(&self, _: &str) -> Option<String> {
                Some(String::new())
            }
        }
        let e = Engine::builtin();
        let mut s = Session::new(&e, EngineSettings::default());
        type_word(&mut s, "hello", &EmptySticky);
        assert!(s.candidates().items.iter().all(|c| !c.text.is_empty()));
    }

    #[test]
    fn ctrl_enter_gives_vowel_harakat() {
        let e = Engine::builtin();
        let mut s = Session::new(&e, EngineSettings::default());
        s.set_dialect(fixed_profile(Dialect::Msa));
        type_word(&mut s, "3allam", &NoUser);
        let idx = s
            .candidates()
            .items
            .iter()
            .position(|c| c.base == "علم")
            .expect("علم offered");
        let c = s.commit(idx, CommitHow::WithHarakat);
        assert_eq!(c.text, "\u{0639}\u{064E}\u{0644}\u{0651}\u{064E}\u{0645}"); // عَلَّم
    }

    #[test]
    fn m5_acceptance_three_words() {
        // M5 acceptance (docs/09 §M5):
        // 1. 3allam → Ctrl+Enter → عَلَّم
        // 2. allah default → اللّه
        // 3. shukran default → شكراً
        let e = Engine::builtin();
        let mut s = Session::new(&e, EngineSettings::default());

        // 1. 3allam
        type_word(&mut s, "3allam", &NoUser);
        let idx = s
            .candidates()
            .items
            .iter()
            .position(|c| c.base == "علم")
            .expect("علم offered");
        let c1 = s.commit(idx, CommitHow::WithHarakat);
        assert_eq!(c1.text, "\u{0639}\u{064E}\u{0644}\u{0651}\u{064E}\u{0645}"); // عَلَّم

        // 2. allah
        type_word(&mut s, "allah", &NoUser);
        assert_eq!(
            s.candidates().items[0].text,
            "\u{0627}\u{0644}\u{0644}\u{0651}\u{0647}" // اللّه
        );
        s.reset();

        // 3. shukran
        type_word(&mut s, "shukran", &NoUser);
        let c3 = s.commit(0, CommitHow::Enter);
        assert_eq!(c3.text, "\u{0634}\u{0643}\u{0631}\u{0627}\u{064B}"); // شكراً
    }

    #[test]
    fn outputs_are_clean() {
        let e = Engine::builtin();
        let mut s = Session::new(&e, EngineSettings::default());
        for w in [
            "mar7aba", "shukran", "wallahi", "3ala", "2albi", "hhhhh", "ok",
        ] {
            type_word(&mut s, w, &NoUser);
            for c in &s.candidates().items {
                assert!(crate::arabic::is_clean_output(&c.text), "{w}: {}", c.text);
                assert_eq!(crate::arabic::canonical_mark_order(&c.text), c.text);
            }
            s.reset();
        }
    }

    #[test]
    fn sacred_negative_tests() {
        // Invariant 2 (docs/08 §2): Allah styling applies only to SACRED set (negative tests: كله، له، ظله)
        assert!(!display::contains_sacred("كله"));
        assert!(!display::contains_sacred("له"));
        assert!(!display::contains_sacred("ظله"));
        assert!(!display::contains_sacred("اللهو"));
        assert!(display::contains_sacred("الله"));
        assert!(display::contains_sacred("والله"));
        assert!(display::contains_sacred("لله"));
        assert!(display::contains_sacred("بالله"));

        let e = Engine::builtin();
        let mut s = Session::new(&e, EngineSettings::default());
        type_word(&mut s, "kull", &NoUser);
        for c in &s.candidates().items {
            assert!(
                !c.text.contains('\u{0670}'),
                "كله or كل must not have dagger alif: {}",
                c.text
            );
        }
    }

    #[test]
    fn reedit_restores_buffer_and_previous_choice() {
        // Invariant 7 (docs/08 §2): commit then re-edit restores the Latin buffer with previous choice
        let e = Engine::builtin();
        let u = MemoryUser::new();
        let mut s = Session::new(&e, EngineSettings::default());
        type_word(&mut s, "mar7aba", &u);
        let list_before = s.candidates().clone();
        assert!(!list_before.is_empty());
        let top_choice = list_before.items[0].base.clone();

        let commit = s.commit(0, CommitHow::Space);
        assert_eq!(commit.base, top_choice);
        assert!(s.is_empty());

        // Simulate re-edit: restore Latin buffer
        s.restore("mar7aba", &u);
        assert_eq!(s.candidates().raw, "mar7aba");
        assert_eq!(s.candidates().items[0].base, top_choice);
    }

    #[test]
    fn property_random_inputs_never_panic() {
        // Property test (docs/08 §1): random ASCII & Unicode never panics, finite scores, bounded list
        let e = Engine::builtin();
        let mut s = Session::new(&e, EngineSettings::default());
        let u = NoUser;

        let test_inputs = [
            "",
            "a",
            "1",
            "123",
            "!",
            "???",
            "abc123xyz",
            "3allam",
            "hhhhhhhhhh",
            "mar7aba ya 7abibi",
            "مرحبا",
            "élégant",
            "   ",
            "\t\n",
            "a'b'c",
            "2026-09-23",
            "verylongarabizistringthatcouldexceedbuffersizesomewherealongtheway1234567890",
        ];

        for &input in &test_inputs {
            s.reset();
            for ch in input.chars() {
                s.push(InputChar::new(ch), &u);
                let list = s.candidates();
                if !s.is_empty() {
                    assert!(list.len() <= e.params().max_candidates);
                    for c in &list.items {
                        if c.kind != CandidateKind::RawLatin {
                            assert!(c.score.is_finite(), "Score must be finite: {:?}", c);
                        }
                    }
                    assert!(list.items.iter().any(|c| c.kind == CandidateKind::RawLatin));
                }
            }
        }
    }
}
