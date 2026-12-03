//! Custom typing shortcuts (docs/03 §6.7, docs/13 `[shortcuts]`): the user's own overrides of how a
//! Latin combination is read, on top of everything the engine already knows.
//!
//! * **Letter shortcuts** (`x = خ`): a Latin combination of 1–4 characters read as the given Arabic
//!   letters *only*, in every word, replacing the engine's readings of that combination.
//! * **Word shortcuts** (`sbkh = صباح الخير`): a whole typed word that offers the given text first.
//! * **Presets**: built-in, named sets of either kind for common writing habits (Owner, 2026-12).
//!
//! The Settings window lists overrides only; the engine's own table is never shown there.

use crate::normalize::{emphatic_symbol, fold, is_token_char};

/// Most letter shortcuts in effect (keystroke path: linear scan, R3).
pub const MAX_LETTERS: usize = 64;
/// Most word shortcuts in effect.
pub const MAX_WORDS: usize = 500;
/// Longest Latin combination of a letter shortcut (the search's longest chunk).
pub const MAX_LETTER_LATIN: usize = 4;
/// Longest Arabic output of a letter shortcut, in letters.
pub const MAX_LETTER_ARABIC: usize = 3;
/// Longest typed word of a word shortcut.
pub const MAX_WORD_LATIN: usize = 24;
/// Longest text of a word shortcut, in characters.
pub const MAX_WORD_TEXT: usize = 80;

/// A built-in preset (Settings shows its names and description; docs/05 §7).
#[derive(Clone, Copy, Debug)]
pub struct Preset {
    /// Stable id stored in `config.toml` (`[shortcuts] presets`).
    pub id: &'static str,
    /// Presets of one group change the same combination: Settings lets only one be on.
    pub group: &'static str,
    pub name_en: &'static str,
    pub name_ar: &'static str,
    pub about_en: &'static str,
    pub about_ar: &'static str,
    /// `(latin, arabic)` letter shortcuts.
    pub letters: &'static [(&'static str, &'static str)],
    /// `(latin, text)` word shortcuts.
    pub words: &'static [(&'static str, &'static str)],
    /// `(typed, result)` examples Settings shows as chips (the texts above stay one language each, so
    /// they read cleanly left-to-right and right-to-left).
    pub examples: &'static [(&'static str, &'static str)],
}

/// The built-in presets. Each one changes what the engine does by default; none repeats it.
pub const PRESETS: &[Preset] = &[
    Preset {
        id: "x-sheen",
        group: "x",
        name_en: "x = ش",
        name_ar: "x = ش",
        about_en: "Moroccan and Algerian habit",
        about_ar: "عادة مغربية وجزائرية",
        letters: &[("x", "ش")],
        words: &[],
        examples: &[("xkoun", "شكون"), ("nxof", "نشوف")],
    },
    Preset {
        id: "x-khaa",
        group: "x",
        name_en: "x = خ",
        name_ar: "x = خ",
        about_en: "For writers who use x for kh",
        about_ar: "لمن يكتب x بدل kh",
        letters: &[("x", "خ")],
        words: &[],
        examples: &[("xaled", "خالد")],
    },
    Preset {
        id: "g-qaf",
        group: "g",
        name_en: "g = ق",
        name_ar: "g = ق",
        about_en: "Gulf, Iraqi, Bedouin and Sudanese speech",
        about_ar: "اللهجات الخليجية والعراقية والبدوية والسودانية",
        letters: &[("g", "ق")],
        words: &[],
        examples: &[("gahwa", "قهوة"), ("galb", "قلب")],
    },
    Preset {
        id: "g-jeem",
        group: "g",
        name_en: "g = ج",
        name_ar: "g = ج",
        about_en: "Egyptian, whatever the dialect guess",
        about_ar: "المصرية، مهما كان تخمين اللهجة",
        letters: &[("g", "ج")],
        words: &[],
        examples: &[("gedid", "جديد"), ("gamal", "جمال")],
    },
    Preset {
        id: "dh-dad",
        group: "dh",
        name_en: "dh = ض",
        name_ar: "dh = ض",
        about_en: "Gulf spelling (dh is otherwise ذ)",
        about_ar: "الكتابة الخليجية (وإلا فإن dh تعني ذ)",
        letters: &[("dh", "ض")],
        words: &[],
        examples: &[("dhaif", "ضيف")],
    },
    Preset {
        id: "four-sheen",
        group: "4",
        name_en: "4 = ش",
        name_ar: "4 = ش",
        about_en: "For writers who use 4 for sh",
        about_ar: "لمن يكتب 4 بدل sh",
        letters: &[("4", "ش")],
        words: &[],
        examples: &[("4oo", "شو")],
    },
    Preset {
        id: "eight-ghain",
        group: "8",
        name_en: "8 = غ",
        name_ar: "8 = غ",
        about_en: "For writers who use 8 for gh",
        about_ar: "لمن يكتب 8 بدل gh",
        letters: &[("8", "غ")],
        words: &[],
        examples: &[("8ali", "غالي")],
    },
    Preset {
        id: "apostrophe-ain",
        group: "'",
        name_en: "' = ع",
        name_ar: "' = ع",
        about_en: "For writers who use an apostrophe for 3",
        about_ar: "لمن يكتب الفاصلة العليا بدل 3",
        letters: &[("'", "ع")],
        words: &[],
        examples: &[("'arab", "عرب"), ("'aref", "عارف")],
    },
    Preset {
        id: "foreign-letters",
        group: "foreign",
        name_en: "p = پ, v = ڤ",
        name_ar: "p = پ، v = ڤ",
        about_en: "Keep foreign sounds in names and brands",
        about_ar: "للأسماء والعلامات الأجنبية",
        letters: &[("p", "پ"), ("v", "ڤ")],
        words: &[],
        examples: &[("video", "ڤيديو"), ("pizza", "پيزا")],
    },
    Preset {
        id: "greetings",
        group: "greetings",
        name_en: "Greetings",
        name_ar: "التحيّات",
        about_en: "Greetings from a few letters",
        about_ar: "التحيّات ببضعة أحرف",
        letters: &[],
        words: &[
            ("s3", "السلام عليكم"),
            ("w3s", "وعليكم السلام"),
            ("sbkh", "صباح الخير"),
            ("msk", "مساء الخير"),
            ("tsb", "تصبح على خير"),
        ],
        examples: &[],
    },
    Preset {
        id: "blessings",
        group: "blessings",
        name_en: "Blessings",
        name_ar: "الأدعية",
        about_en: "Blessings written in full",
        about_ar: "الأدعية كاملة",
        letters: &[],
        words: &[
            ("swt", "سبحانه وتعالى"),
            ("saws", "صلى الله عليه وسلم"),
            ("3s", "عليه السلام"),
        ],
        examples: &[],
    },
];

/// The preset with this id.
pub fn preset(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.id == id)
}

/// Why a shortcut entry was refused (Settings shows the message next to the row).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntryError {
    pub en: &'static str,
    pub ar: &'static str,
    /// The problem is on the Latin side (else the Arabic side).
    pub latin: bool,
}

/// An error on the Latin side.
const fn err(en: &'static str, ar: &'static str) -> EntryError {
    EntryError {
        en,
        ar,
        latin: true,
    }
}

/// An error on the Arabic side.
const fn err_ar(en: &'static str, ar: &'static str) -> EntryError {
    EntryError {
        en,
        ar,
        latin: false,
    }
}

/// Split `latin=arabic` (the `config.toml` form) at the first `=`.
pub fn split_entry(entry: &str) -> Option<(&str, &str)> {
    let (l, a) = entry.split_once('=')?;
    Some((l.trim(), a.trim()))
}

/// Latin side as symbols: folded, lowercase, except capital T S D Z H, which keep their emphatic
/// meaning (`D = ض` is the emphatic d) — `LatinBuffer` gives a mid-word capital the same symbol.
fn latin_syms(latin: &str) -> Result<Vec<char>, EntryError> {
    if latin.is_empty() {
        return Err(err("type the Latin letters", "اكتب الأحرف اللاتينية"));
    }
    let mut out = Vec::new();
    for c in latin.chars() {
        if !is_token_char(c) {
            return Err(err(
                "use only letters, digits and the apostrophe on the Latin side",
                "استخدم الأحرف والأرقام والفاصلة العليا فقط في الجانب اللاتيني",
            ));
        }
        let f = fold(c);
        out.push(if f.is_ascii_uppercase() {
            emphatic_symbol(f).unwrap_or(f.to_ascii_lowercase())
        } else {
            f
        });
    }
    Ok(out)
}

fn check_text(text: &str) -> Result<(), EntryError> {
    if text
        .chars()
        .any(|c| c == '"' || c == ',' || c == '=' || c.is_control())
    {
        return Err(err_ar(
            "the Arabic side cannot contain \" , = or line breaks (use the Arabic comma ،)",
            "لا يمكن أن يحتوي النص العربي على \" أو , أو = (استخدم الفاصلة العربية ،)",
        ));
    }
    Ok(())
}

/// A valid letter shortcut: Latin symbols and the Arabic letter codes.
pub fn parse_letter(latin: &str, arabic: &str) -> Result<(Vec<char>, Vec<u8>), EntryError> {
    let syms = latin_syms(latin)?;
    if syms.len() > MAX_LETTER_LATIN {
        return Err(err(
            "a letter shortcut is 1 to 4 Latin characters (use a word shortcut for longer)",
            "اختصار الحرف من حرف إلى 4 أحرف لاتينية (للأطول استخدم اختصار كلمة)",
        ));
    }
    check_text(arabic)?;
    let codes = crate::alphabet::encode(arabic)
        .filter(|c| !c.is_empty())
        .ok_or(err_ar(
            "a letter shortcut gives Arabic letters only, no spaces or harakat",
            "اختصار الحرف يعطي أحرفاً عربية فقط، بلا مسافات أو حركات",
        ))?;
    if codes.len() > MAX_LETTER_ARABIC {
        return Err(err_ar(
            "a letter shortcut gives 1 to 3 Arabic letters",
            "اختصار الحرف يعطي من حرف إلى 3 أحرف عربية",
        ));
    }
    Ok((syms, codes))
}

/// A valid word shortcut: the normalized typed word and the text.
pub fn parse_word(latin: &str, text: &str) -> Result<(String, String), EntryError> {
    let key = word_key(latin);
    let n = latin_syms(latin)?.len();
    if n > MAX_WORD_LATIN {
        return Err(err(
            "a word shortcut is at most 24 Latin characters",
            "اختصار الكلمة 24 حرفاً لاتينياً على الأكثر",
        ));
    }
    if key.chars().all(|c| c.is_ascii_digit()) {
        return Err(err(
            "a word shortcut needs a letter: numbers stay numbers",
            "اختصار الكلمة يحتاج حرفاً: الأرقام تبقى أرقاماً",
        ));
    }
    check_text(text)?;
    if !text.chars().any(crate::alphabet::is_letter) {
        return Err(err_ar("type the Arabic text", "اكتب النص العربي"));
    }
    if text.chars().count() > MAX_WORD_TEXT {
        return Err(err_ar(
            "the Arabic text is at most 80 characters",
            "النص العربي 80 حرفاً على الأكثر",
        ));
    }
    Ok((key, text.to_string()))
}

/// The key a typed word is matched by: folded and lowercase (`Sbkh` and `sbkh` match).
pub fn word_key(latin: &str) -> String {
    latin
        .chars()
        .filter(|&c| is_token_char(c))
        .map(|c| fold(c).to_ascii_lowercase())
        .collect()
}

/// The shortcuts in effect, compiled from `[shortcuts]` (built when the config changes, never on the
/// keystroke path).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shortcuts {
    /// `(latin symbols, readings)`; several readings share the probability equally.
    letters: Vec<(Vec<char>, Vec<Vec<u8>>)>,
    /// `(word key, text)` in the order they are offered.
    words: Vec<(String, String)>,
}

impl Shortcuts {
    /// Compile presets and the user's own `latin=arabic` entries. The user's entries come first and
    /// replace a preset's reading of the same combination; invalid entries are skipped.
    pub fn build(presets: &[String], letters: &[String], words: &[String]) -> Self {
        let mut s = Shortcuts::default();
        let mut user_letters: Vec<Vec<char>> = Vec::new();
        for (l, a) in letters.iter().filter_map(|e| split_entry(e)) {
            if let Ok((syms, codes)) = parse_letter(l, a) {
                user_letters.push(syms.clone());
                s.add_letter(syms, codes);
            }
        }
        for (l, a) in words.iter().filter_map(|e| split_entry(e)) {
            if let Ok((k, t)) = parse_word(l, a) {
                s.add_word(k, t);
            }
        }
        let mut groups: Vec<&str> = Vec::new();
        for p in presets.iter().filter_map(|id| preset(id)) {
            if groups.contains(&p.group) {
                continue; // one preset per group (Settings enforces it too)
            }
            groups.push(p.group);
            for (l, a) in p.letters {
                if let Ok((syms, codes)) = parse_letter(l, a) {
                    if !user_letters.contains(&syms) {
                        s.add_letter(syms, codes);
                    }
                }
            }
            for (l, a) in p.words {
                if let Ok((k, t)) = parse_word(l, a) {
                    s.add_word(k, t);
                }
            }
        }
        s
    }

    fn add_letter(&mut self, syms: Vec<char>, codes: Vec<u8>) {
        if let Some((_, r)) = self.letters.iter_mut().find(|(l, _)| *l == syms) {
            if !r.contains(&codes) {
                r.push(codes);
            }
        } else if self.letters.len() < MAX_LETTERS {
            self.letters.push((syms, vec![codes]));
        }
    }

    fn add_word(&mut self, key: String, text: String) {
        if self.words.len() < MAX_WORDS && !self.words.iter().any(|(k, t)| *k == key && *t == text)
        {
            self.words.push((key, text));
        }
    }

    pub fn is_empty(&self) -> bool {
        self.letters.is_empty() && self.words.is_empty()
    }

    /// The readings that replace the engine's for this Latin chunk, if the user set any.
    pub fn letter(&self, chunk: &[char]) -> Option<&[Vec<u8>]> {
        self.letters
            .iter()
            .find(|(l, _)| l == chunk)
            .map(|(_, r)| r.as_slice())
    }

    /// Longest Latin combination of a letter shortcut (0 without any).
    pub fn max_letter_len(&self) -> usize {
        self.letters.iter().map(|(l, _)| l.len()).max().unwrap_or(0)
    }

    /// The search rules of `chunk` when a letter shortcut decides it (docs/03 §6.7): its readings with
    /// equal probability, or — for a doubled shortcut combination (`xx` with `x = خ`) — the shadda
    /// reading. `None` leaves the chunk to the engine.
    pub fn rules(&self, chunk: &[char], p_gem: f32) -> Option<Vec<crate::seed::EffRule>> {
        if self.letters.is_empty() {
            return None;
        }
        if let Some(r) = self.letter(chunk) {
            let lp = -(r.len() as f32).ln();
            return Some(
                r.iter()
                    .map(|a| crate::seed::EffRule {
                        arabic: a.clone(),
                        lp,
                        flags: 0,
                    })
                    .collect(),
            );
        }
        let half = chunk.len() / 2;
        if half == 0 || !chunk.len().is_multiple_of(2) || chunk[..half] != chunk[half..] {
            return None;
        }
        let r = self.letter(&chunk[..half])?;
        let lp = -(r.len() as f32).ln() + p_gem.max(1e-6).ln();
        let gem: Vec<crate::seed::EffRule> = r
            .iter()
            .filter(|a| a.len() == 1)
            .map(|a| crate::seed::EffRule {
                arabic: a.clone(),
                lp,
                flags: crate::seed::F_GEM,
            })
            .collect();
        (!gem.is_empty()).then_some(gem)
    }

    /// The texts offered first for this typed word (`raw` as typed).
    pub fn words_for<'a>(&'a self, raw: &str) -> impl Iterator<Item = &'a str> + 'a {
        let key = word_key(raw);
        self.words
            .iter()
            .filter(move |(k, _)| *k == key)
            .map(|(_, t)| t.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_are_valid_and_unique() {
        for (i, p) in PRESETS.iter().enumerate() {
            assert!(PRESETS[..i].iter().all(|q| q.id != p.id), "{}", p.id);
            for (l, a) in p.letters {
                parse_letter(l, a).unwrap_or_else(|e| panic!("{}: {l}={a}: {}", p.id, e.en));
            }
            for (l, a) in p.words {
                parse_word(l, a).unwrap_or_else(|e| panic!("{}: {l}={a}: {}", p.id, e.en));
            }
            assert!(!p.letters.is_empty() || !p.words.is_empty());
        }
    }

    #[test]
    fn entries_are_validated() {
        assert_eq!(parse_letter("x", "خ").unwrap(), (vec!['x'], vec![14])); // U+062E
        assert_eq!(
            parse_letter("D", "ض").unwrap().0,
            vec![crate::normalize::EMPH_D]
        );
        assert_eq!(parse_letter("7'", "خ").unwrap().0, vec!['7', '\'']);
        assert!(parse_letter("", "خ").is_err());
        assert!(parse_letter("abcde", "خ").is_err());
        assert!(parse_letter("x", "خَ").is_err()); // U+062E U+064E: harakat are not letters
        assert!(parse_letter("x", "x").is_err());
        assert!(parse_letter("x-", "خ").is_err());
        assert!(parse_letter("x", "خخخخ").is_err());
        assert_eq!(parse_word("Sbkh", "صباح الخير").unwrap().0, "sbkh");
        assert!(parse_word("123", "مرحبا").is_err());
        assert!(parse_word("hi", "a, b").is_err());
        assert!(parse_word("hi", "\"مرحبا\"").is_err());
        assert!(parse_word("hi", "hello").is_err());
        assert!(parse_word("hi there", "مرحبا").is_err());
    }

    #[test]
    fn user_entries_replace_presets_and_groups_are_exclusive() {
        let s = Shortcuts::build(
            &["x-khaa".into(), "x-sheen".into(), "greetings".into()],
            &["x=كس".into(), "x=ش".into(), "bad".into(), "q=".into()],
            &["sbkh=صباحو".into()],
        );
        // The user's two x readings, not the preset's خ.
        assert_eq!(s.letter(&['x']).unwrap(), &[vec![29, 19], vec![20]]);
        // The user's word first, then the preset's.
        let w: Vec<&str> = s.words_for("SBKH").collect();
        assert_eq!(w, ["صباحو", "صباح الخير"]);
        assert!(s.letter(&['q']).is_none());

        // x-sheen is skipped: x-khaa already took the x group.
        let p = Shortcuts::build(&["x-khaa".into(), "x-sheen".into()], &[], &[]);
        assert_eq!(p.letter(&['x']).unwrap(), &[vec![14]]);
        assert!(Shortcuts::build(&["nope".into()], &[], &[]).is_empty());
    }
}
