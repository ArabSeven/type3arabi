//! Segmentation constraints shared by the lexicon lattice (`search.rs`) and the OOV path (`oov.rs`)
//! (docs/03 §4.6). They decide how a word may be cut into Latin chunks, independent of the data.

use crate::seed::EffRule;

/// T3A codes a lone apostrophe may stand for: the hamza family and ع (docs/03 §4.6).
const APOSTROPHE_LETTERS: [u8; 7] = [1, 2, 3, 4, 5, 6, 25]; // ء آ أ ؤ إ ئ ع

/// True if the word may not be cut between `syms[at - 1]` and `syms[at]`: an apostrophe after a digit
/// (`7'` = خ, `3'` = غ, `6'` = ظ, `9'` = ض) only ever modifies that digit. After a letter (`d'` = ض,
/// `s'` = ص) it may also be a hamza (`mas'oul` = مسؤول), so there the cut is allowed and pays
/// [`digraph_split_lp`] instead — except when the whole token is that letter and the apostrophe
/// (`d'` alone is ض, nobody types د + hamza). The same holds for a token that is exactly a consonant
/// digraph (`th` alone is ث, not ته). `known` says whether a Latin chunk has rules.
pub fn bound_at(syms: &[char], at: usize, known: impl Fn(&[char]) -> bool) -> bool {
    if at == 0 || at >= syms.len() {
        return false;
    }
    let (prev, cur) = (syms[at - 1], syms[at]);
    let whole_token = syms.len() == 2 && !matches!(prev, 'a' | 'e' | 'i' | 'o' | 'u' | 'h' | '\'');
    let bound = match cur {
        '\'' => prev.is_ascii_digit() || whole_token,
        'h' => whole_token,
        _ => false,
    };
    bound && known(&[prev, cur])
}

/// True unless the chunk `syms[start..end]` cuts through a bound apostrophe on either side.
pub fn chunk_allowed(
    syms: &[char],
    start: usize,
    end: usize,
    known: impl Fn(&[char]) -> bool,
) -> bool {
    !bound_at(syms, start, &known) && !bound_at(syms, end, &known)
}

/// A lone apostrophe is a hamza (or ع) sign, nothing else. Trained tables also learned it as ض, ظ,
/// ل … from pairs whose `9'`/`6'` the aligner split; those readings are dropped here.
pub fn filter_lone_apostrophe(chunk: &[char], rules: &mut Vec<EffRule>) {
    if chunk == ['\''] {
        rules.retain(|r| r.arabic.len() == 1 && APOSTROPHE_LETTERS.contains(&r.arabic[0]));
    }
}

/// Log-penalty for reading a two-symbol chunk as two separate steps (docs/03 §4.6): this
/// single-symbol step `h` or `'` follows a single-letter step and `th`, `sh`, `kh`, `gh`, `dh`, `d'`,
/// `s'` (…) is a chunk of its own, so `th` → ته and `d'` → دء pay `ln p_split` against ث and ض.
pub fn digraph_split_lp(
    prev_latin: &[char],
    chunk: &[char],
    p_split: f32,
    known: impl Fn(&[char]) -> bool,
) -> f32 {
    let second = match chunk {
        ['h'] => 'h',
        ['\''] => '\'',
        _ => return 0.0,
    };
    if prev_latin.len() == 1
        && !matches!(prev_latin[0], 'a' | 'e' | 'i' | 'o' | 'u' | 'h' | '\'')
        && !prev_latin[0].is_ascii_digit()
        && known(&[prev_latin[0], second])
        && p_split < 1.0
    {
        p_split.max(1e-6).ln()
    } else {
        0.0
    }
}

/// Seed floor (docs/03 §4.7): a reading the hand-written seed gives `P_seed` never scores below
/// `floor · P_seed`, whatever the trained table learned. EM let some conventions of one corpus erase
/// those of another (Jordanian data spells ة as `-a`, so final `-e` → ة fell to 0.003 and Lebanese
/// `sene` = سنة was lost).
pub fn apply_seed_floor(rules: &mut Vec<EffRule>, seed: Vec<EffRule>, floor: f32) {
    if floor <= 0.0 {
        return;
    }
    let lf = floor.ln();
    for p in seed {
        let min = p.lp + lf;
        match rules
            .iter_mut()
            .find(|r| r.arabic == p.arabic && r.flags == p.flags)
        {
            Some(r) => r.lp = r.lp.max(min),
            None => rules.push(EffRule { lp: min, ..p }),
        }
    }
}

/// Blend the plain and emphatic readings of a word-initial chunk typed with a capital emphatic letter
/// (docs/03 §3 step 2a): `P = w · P_emph + (1 − w) · P_plain`. When the emphatic chunk has no rules
/// (`Sh`: a sentence-case digraph), the plain rules stand unchanged.
pub fn blend_initial(plain: Vec<EffRule>, emph: Vec<EffRule>, w: f32) -> Vec<EffRule> {
    if emph.is_empty() {
        return plain;
    }
    let (lw, lp) = (w.clamp(1e-6, 1.0).ln(), (1.0 - w).clamp(1e-6, 1.0).ln());
    let mut out: Vec<EffRule> = Vec::with_capacity(plain.len() + emph.len());
    for (r, add) in plain
        .into_iter()
        .map(|r| (r, lp))
        .chain(emph.into_iter().map(|r| (r, lw)))
    {
        let lpv = r.lp + add;
        match out
            .iter_mut()
            .find(|e| e.arabic == r.arabic && e.flags == r.flags)
        {
            Some(e) => {
                let m = e.lp.max(lpv);
                e.lp = m + ((e.lp - m).exp() + (lpv - m).exp()).ln();
            }
            None => out.push(EffRule { lp: lpv, ..r }),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(c: &[char]) -> bool {
        matches!(c, ['7', '\''] | ['d', '\''] | ['t', 'h'])
    }

    #[test]
    fn apostrophe_binds_to_the_symbol_before_it() {
        let s: Vec<char> = "7'alas".chars().collect();
        assert!(bound_at(&s, 1, known));
        let s2: Vec<char> = "d'aif".chars().collect();
        assert!(!bound_at(&s2, 1, known)); // after a letter: may be a hamza, split pays instead
        assert!(digraph_split_lp(&['d'], &['\''], 0.5, known) < 0.0);
        assert!(!chunk_allowed(&s, 1, 2, known)); // lone ' after 7
        assert!(!chunk_allowed(&s, 0, 1, known)); // lone 7 before '
        assert!(chunk_allowed(&s, 0, 2, known)); // 7'
        let s: Vec<char> = "ma'a".chars().collect();
        assert!(chunk_allowed(&s, 2, 3, known)); // a' is no chunk: hamza
    }

    #[test]
    fn lone_apostrophe_is_only_hamza_or_ain() {
        let mut r = vec![
            EffRule {
                arabic: vec![1],
                lp: -0.5,
                flags: 0,
            },
            EffRule {
                arabic: vec![24],
                lp: -1.0,
                flags: 0,
            },
        ];
        filter_lone_apostrophe(&['\''], &mut r);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].arabic, vec![1]);
    }

    #[test]
    fn digraph_split_pays_only_for_known_digraphs() {
        assert!(digraph_split_lp(&['t'], &['h'], 0.2, known) < 0.0);
        assert_eq!(digraph_split_lp(&['b'], &['h'], 0.2, known), 0.0);
        assert_eq!(digraph_split_lp(&['t'], &['h'], 1.0, known), 0.0);
    }

    #[test]
    fn blend_sums_probabilities() {
        let p = vec![EffRule {
            arabic: vec![15],
            lp: 0.8f32.ln(),
            flags: 0,
        }];
        let e = vec![
            EffRule {
                arabic: vec![22],
                lp: 0.8f32.ln(),
                flags: 0,
            },
            EffRule {
                arabic: vec![15],
                lp: 0.2f32.ln(),
                flags: 0,
            },
        ];
        let b = blend_initial(p, e, 0.6);
        let d = b.iter().find(|r| r.arabic == [15]).unwrap().lp.exp();
        let z = b.iter().find(|r| r.arabic == [22]).unwrap().lp.exp();
        assert!((d - (0.4 * 0.8 + 0.6 * 0.2)).abs() < 1e-5);
        assert!((z - 0.48).abs() < 1e-5);
    }
}
