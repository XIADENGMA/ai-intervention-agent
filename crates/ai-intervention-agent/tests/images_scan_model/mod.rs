//! The model of the chance that random bytes match a pattern, ported from the test file
//! `tests/test_upload_scan_does_not_drop_clean_images_r869.py`.
//!
//! A pattern made of characters, escapes, classes and repeats becomes a chain of atoms. An atom is a
//! set of byte values, optional or not, looping or not. The chain runs as a nondeterministic
//! automaton, and the probability mass is pushed through its subset states one random byte at a
//! time, until the mass that has not matched or died is negligible.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use regex::bytes::RegexBuilder;

/// A piece of a pattern with the least and the most times it repeats.
pub type Piece = (String, u32, Option<u32>);

/// `{m}`, `{m,}` or `{m,n}` at the start of `rest`: the two counts and the width of the text.
fn braces(rest: &[char]) -> Option<(u32, Option<u32>, usize)> {
    let digits = |from: usize| {
        rest[from..]
            .iter()
            .take_while(|c| c.is_ascii_digit())
            .count()
    };
    let number = |from: usize, count: usize| -> Option<u32> {
        rest[from..from + count]
            .iter()
            .collect::<String>()
            .parse()
            .ok()
    };
    let mut at = 1;
    let first = digits(at);
    if first == 0 {
        return None;
    }
    let minimum = number(at, first)?;
    at += first;
    let maximum = if rest.get(at) == Some(&',') {
        at += 1;
        let second = digits(at);
        let maximum = if second == 0 {
            None
        } else {
            Some(number(at, second)?)
        };
        at += second;
        maximum
    } else {
        Some(minimum)
    };
    (rest.get(at) == Some(&'}')).then_some((minimum, maximum, at + 1))
}

/// The pieces of a pattern made of characters, escapes (`\s`, `\(`, `\x41`), classes (`[^>]`,
/// `[A-Za-z_]`) and the repeats `* + ? {m} {m,} {m,n}`. What the model cannot read is an error.
pub fn pieces(source: &str) -> Result<Vec<Piece>, String> {
    let chars: Vec<char> = source.chars().collect();
    let at = |index: usize| chars.get(index).copied();
    let text = |from: usize, to: usize| -> String {
        chars[from.min(chars.len())..to.min(chars.len())]
            .iter()
            .collect()
    };
    let mut found = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        let char = chars[index];
        let piece = match char {
            '\\' => {
                let width = if at(index + 1) == Some('x') { 4 } else { 2 };
                text(index, index + width)
            }
            '[' => {
                let mut end = index + 1;
                if at(end) == Some('^') {
                    end += 1;
                }
                if at(end) == Some(']') {
                    end += 1;
                }
                while end < chars.len() && chars[end] != ']' {
                    end += if chars[end] == '\\' { 2 } else { 1 };
                }
                if end >= chars.len() {
                    return Err(format!("unterminated class in '{source}'"));
                }
                text(index, end + 1)
            }
            '(' | ')' | '|' | '^' | '$' => return Err(format!("'{char}' in '{source}'")),
            '*' | '+' | '?' | '{' => {
                return Err(format!("a repeat with nothing to repeat in '{source}'"));
            }
            other => other.to_string(),
        };
        index += piece.chars().count();
        let (minimum, maximum, width) = match at(index) {
            Some('*') => (0, None, 1),
            Some('+') => (1, None, 1),
            Some('?') => (0, Some(1), 1),
            Some('{') => braces(&chars[index..]).unwrap_or((1, Some(1), 0)),
            _ => (1, Some(1), 0),
        };
        if width > 0 {
            index += width;
            if matches!(at(index), Some('?' | '+')) {
                return Err(format!("a lazy or possessive repeat in '{source}'"));
            }
        }
        found.push((piece, minimum, maximum));
    }
    Ok(found)
}

struct Atom {
    members: Vec<bool>,
    optional: bool,
    looping: bool,
}

/// Which of the 256 byte values one piece matches. The match ignores case, as the patterns of the
/// validator do.
fn members_of(piece: &str) -> Vec<bool> {
    let regex = RegexBuilder::new(&format!("^(?:{piece})$"))
        .case_insensitive(true)
        .unicode(false)
        .build()
        .unwrap_or_else(|error| panic!("the piece {piece:?} is no pattern: {error}"));
    (0..=255u8).map(|byte| regex.is_match(&[byte])).collect()
}

fn closure(
    atoms: &[Atom],
    accept: usize,
    states: impl IntoIterator<Item = usize>,
) -> BTreeSet<usize> {
    let mut reached = BTreeSet::new();
    for mut state in states {
        reached.insert(state);
        while state < accept && atoms[state].optional {
            state += 1;
            reached.insert(state);
        }
    }
    reached
}

/// The chance that random bytes match `pattern` starting at one given position, counting every way
/// it can match (a repeat may keep going until what follows it fits).
pub fn chance_at_a_position(pattern: &str) -> Result<f64, String> {
    let mut atoms: Vec<Atom> = Vec::new();
    for (piece, minimum, maximum) in pieces(pattern)? {
        let members = members_of(&piece);
        let atom = |optional: bool, looping: bool| Atom {
            members: members.clone(),
            optional,
            looping,
        };
        for _ in 0..minimum {
            atoms.push(atom(false, false));
        }
        match maximum {
            None => atoms.push(atom(true, true)),
            Some(maximum) => {
                for _ in minimum..maximum {
                    atoms.push(atom(true, false));
                }
            }
        }
    }
    let accept = atoms.len();

    // Byte values that no atom tells apart behave alike, so one of each group stands for all.
    let mut groups: Vec<(Vec<usize>, Vec<u8>)> = Vec::new();
    for value in 0..=255u8 {
        let signature: Vec<usize> = (0..atoms.len())
            .filter(|&i| atoms[i].members[usize::from(value)])
            .collect();
        match groups.iter_mut().find(|(known, _)| *known == signature) {
            Some((_, values)) => values.push(value),
            None => groups.push((signature, vec![value])),
        }
    }
    let classes: Vec<(u8, usize)> = groups
        .iter()
        .map(|(_, values)| (values[0], values.len()))
        .collect();

    let start = closure(&atoms, accept, [0]);
    if start.contains(&accept) {
        return Ok(1.0);
    }
    let mut live: BTreeMap<BTreeSet<usize>, f64> = BTreeMap::from([(start, 1.0)]);
    let mut matched = 0.0_f64;
    let mut steps: HashMap<(BTreeSet<usize>, u8), BTreeSet<usize>> = HashMap::new();
    for _ in 0..20_000 {
        let mut following: BTreeMap<BTreeSet<usize>, f64> = BTreeMap::new();
        for (state, mass) in &live {
            for &(representative, count) in &classes {
                let target = steps
                    .entry((state.clone(), representative))
                    .or_insert_with(|| {
                        let mut targets = BTreeSet::new();
                        for &j in state {
                            if j < accept && atoms[j].members[usize::from(representative)] {
                                targets.insert(j + 1);
                                if atoms[j].looping {
                                    targets.insert(j);
                                }
                            }
                        }
                        closure(&atoms, accept, targets)
                    });
                if target.is_empty() {
                    continue;
                }
                let weight = mass * count as f64 / 256.0;
                if target.contains(&accept) {
                    matched += weight;
                } else {
                    *following.entry(target.clone()).or_insert(0.0) += weight;
                }
            }
        }
        live = following;
        if live.is_empty() || (matched != 0.0 && live.values().sum::<f64>() < matched * 1e-9) {
            break;
        }
    }
    Ok(matched)
}
