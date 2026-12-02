//! Python's `str.casefold()`.
//!
//! `str::to_lowercase` is not the same: it keeps the sharp s, picks the final sigma by
//! context and leaves a dozen scripts alone. The table is generated from the oracle.

use super::casefold_table::CASEFOLD;

/// `text.casefold()`.
pub fn casefold(text: &str) -> String {
    let mut folded = String::with_capacity(text.len());
    for c in text.chars() {
        match CASEFOLD.binary_search_by_key(&u32::from(c), |(code, _)| *code) {
            Ok(index) => folded.push_str(CASEFOLD[index].1),
            Err(_) => folded.push(c),
        }
    }
    folded
}
