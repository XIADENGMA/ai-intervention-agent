//! Python's character rules, as the patterns of `local_images.py` use them.
//!
//! The `regex` crate and the standard library are close to Python but not equal. `\w` is
//! `str.isalnum()` or `_`, and the alphanumeric characters of the Unicode version of Python 3.13
//! differ from those of Rust. Under `re.IGNORECASE`, `i` stands for `ı` and `İ` as well, and `s`
//! for `ſ`. `urllib.parse.unquote` decodes each run of ASCII on its own. Tests compare every
//! function here with Python on every code point or on recorded texts.

use std::cmp::Ordering;

use crate::mcp::charclass_table::ALNUM;

fn in_ranges(table: &[(u32, u32)], c: char) -> bool {
    let code = u32::from(c);
    table
        .binary_search_by(|&(first, last)| {
            if code < first {
                Ordering::Greater
            } else if code > last {
                Ordering::Less
            } else {
                Ordering::Equal
            }
        })
        .is_ok()
}

/// `\w` for a `str` pattern: a letter or digit of any script, or `_`.
pub fn is_word(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphanumeric() || c == '_';
    }
    in_ranges(ALNUM, c)
}

/// Whether `c` matches the ASCII letter `letter` under `re.IGNORECASE`.
///
/// Python lower-cases the character and compares, with the odd cases of Unicode added: the dotted
/// and the dotless `i` stand for `i`, and the long `ſ` stands for `s`. The letters `m`, `g`, `r`
/// and `c` have no such twin. The Kelvin sign stands for `k`, which no pattern of this module
/// uses.
pub fn folds_to(c: char, letter: char) -> bool {
    match letter {
        'i' => matches!(c, 'i' | 'I' | '\u{130}' | '\u{131}'),
        's' => matches!(c, 's' | 'S' | '\u{17f}'),
        _ => c.eq_ignore_ascii_case(&letter),
    }
}

/// `_WHITESPACE`: the four characters that the scanner skips between the parts of a reference.
pub fn is_blank(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\n')
}

fn hex_value(byte: u8) -> Option<u8> {
    char::from(byte)
        .to_digit(16)
        .and_then(|digit| u8::try_from(digit).ok())
}

fn flush(out: &mut String, run: &mut Vec<u8>) {
    if !run.is_empty() {
        out.push_str(&String::from_utf8_lossy(run));
        run.clear();
    }
}

/// `urllib.parse.unquote(text)`.
///
/// A `%` followed by two hex digits is one byte. Any other `%` stays. The bytes of one run of ASCII
/// are decoded as UTF-8 together, and an invalid sequence becomes U+FFFD. A character outside
/// ASCII ends the run, so `%C3` before `é` is not joined with it.
pub fn unquote(text: &str) -> String {
    if !text.contains('%') {
        return text.to_owned();
    }
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut run: Vec<u8> = Vec::with_capacity(text.len());
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte >= 0x80 {
            flush(&mut out, &mut run);
            // A character outside ASCII is copied whole. `index` is on its first byte.
            let width = text[index..].chars().next().map_or(1, char::len_utf8);
            out.push_str(&text[index..index + width]);
            index += width;
            continue;
        }
        if byte == b'%'
            && let (Some(high), Some(low)) = (
                bytes.get(index + 1).copied().and_then(hex_value),
                bytes.get(index + 2).copied().and_then(hex_value),
            )
        {
            run.push((high << 4) | low);
            index += 3;
            continue;
        }
        run.push(byte);
        index += 1;
    }
    flush(&mut out, &mut run);
    out
}

/// `urllib.parse.quote(text, safe="")`: every byte of the UTF-8 form that is not a letter, a digit
/// or one of `_.-~` becomes `%XX` in upper case.
pub fn quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_percent_escape_is_one_byte_and_a_run_is_decoded_as_a_whole() {
        assert_eq!(unquote("a%20b"), "a b");
        assert_eq!(unquote("%C3%A9"), "\u{e9}");
        assert_eq!(unquote("%E2%82%AC"), "\u{20ac}");
        assert_eq!(unquote("%C3"), "\u{fffd}");
        assert_eq!(unquote("%C3\u{e9}"), "\u{fffd}\u{e9}");
        assert_eq!(unquote("%zz%4%"), "%zz%4%");
        assert_eq!(unquote("100%"), "100%");
        assert_eq!(unquote("%252e"), "%2e");
    }

    #[test]
    fn quote_leaves_the_unreserved_characters_and_escapes_the_rest_in_upper_case() {
        assert_eq!(quote("task-1_a.b~c"), "task-1_a.b~c");
        assert_eq!(quote("a b/c"), "a%20b%2Fc");
        assert_eq!(quote("\u{e9}"), "%C3%A9");
        assert_eq!(quote(""), "");
    }

    #[test]
    fn the_twins_of_the_letters_are_those_of_python() {
        assert!(folds_to('\u{130}', 'i') && folds_to('\u{131}', 'i'));
        assert!(folds_to('\u{17f}', 's') && !folds_to('\u{17f}', 'r'));
        assert!(folds_to('G', 'g') && !folds_to('h', 'g'));
        assert!(!is_word('-') && is_word('_') && is_word('\u{e9}') && !is_word('\u{301}'));
    }
}
