//! `html.unescape` and `html.escape` of the Python standard library.
//!
//! `unescape` needs the table of the HTML 5 character references, which `gen_py_tables.py` writes
//! out of Python's own `html.entities`. The rest is the regular expression of `html.__init__` and
//! the function that replaces each match.

use super::html5_table::{INVALID_CHARREFS, INVALID_CODEPOINTS, NAMED};

/// The longest name that the pattern accepts, without its `;`.
const NAME_LIMIT: usize = 32;
/// Above this a number is no character, and the digits after it do not matter.
const LAST_CODE_POINT: u64 = 0x10_FFFF;

fn named(name: &str) -> Option<&'static str> {
    NAMED
        .binary_search_by(|&(key, _)| key.cmp(name))
        .ok()
        .map(|index| NAMED[index].1)
}

/// The text of a numeric reference: the replacement table first, then the rules for the code
/// points that no document may hold.
fn numeric(number: u64) -> String {
    if let Ok(small) = u32::try_from(number)
        && let Some(&(_, text)) = INVALID_CHARREFS.iter().find(|&&(code, _)| code == small)
    {
        return text.to_owned();
    }
    if (0xD800..=0xDFFF).contains(&number) || number > LAST_CODE_POINT {
        return "\u{fffd}".to_owned();
    }
    let Ok(code) = u32::try_from(number) else {
        return "\u{fffd}".to_owned();
    };
    if INVALID_CODEPOINTS
        .iter()
        .any(|&(first, last)| (first..=last).contains(&code))
    {
        return String::new();
    }
    char::from_u32(code).map_or_else(|| "\u{fffd}".to_owned(), String::from)
}

/// The value of digits in `radix`, where anything past the last code point counts as one number.
fn value_of(digits: &[char], radix: u32) -> u64 {
    let mut value: u64 = 0;
    for digit in digits {
        let step = u64::from(digit.to_digit(radix).unwrap_or(0));
        value = value
            .saturating_mul(u64::from(radix))
            .saturating_add(step)
            .min(LAST_CODE_POINT + 1);
    }
    value
}

/// A named reference. The whole name with its `;` goes first. If it is unknown, the longest
/// prefix that is a name wins, which is how a browser reads `&ampx` and `&notit;`.
fn named_reference(name: &[char]) -> String {
    let whole: String = name.iter().collect();
    if let Some(text) = named(&whole) {
        return text.to_owned();
    }
    for length in (2..name.len()).rev() {
        let prefix: String = name[..length].iter().collect();
        if let Some(text) = named(&prefix) {
            let rest: String = name[length..].iter().collect();
            return format!("{text}{rest}");
        }
    }
    format!("&{whole}")
}

/// Match `_charref` at the start of what follows an `&`. The result is the number of characters
/// that the match uses and what replaces the `&` and them. `None` means the `&` stays.
fn charref(rest: &[char]) -> Option<(usize, String)> {
    let first = *rest.first()?;
    if first == '#' {
        let hex = matches!(rest.get(1), Some('x' | 'X'));
        let (radix, start) = if hex { (16, 2) } else { (10, 1) };
        let length = rest[start..]
            .iter()
            .take_while(|c| c.is_digit(radix))
            .count();
        if length == 0 {
            return None;
        }
        let end = start + length;
        let number = value_of(&rest[start..end], radix);
        let semicolon = usize::from(rest.get(end) == Some(&';'));
        return Some((end + semicolon, numeric(number)));
    }
    let length = rest
        .iter()
        .take(NAME_LIMIT)
        .take_while(|c| !matches!(c, '\t' | '\n' | '\u{0c}' | ' ' | '<' | '&' | '#' | ';'))
        .count();
    if length == 0 {
        return None;
    }
    let semicolon = rest.get(length) == Some(&';');
    let end = length + usize::from(semicolon);
    Some((end, named_reference(&rest[..end])))
}

/// `html.unescape(text)`.
pub fn unescape(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut index = 0;
    while index < chars.len() {
        if chars[index] == '&'
            && let Some((used, replacement)) = charref(&chars[index + 1..])
        {
            out.push_str(&replacement);
            index += 1 + used;
            continue;
        }
        out.push(chars[index]);
        index += 1;
    }
    out
}

/// `html.escape(text)` with `quote=True`.
pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#x27;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_numbers_and_the_longest_prefix_are_read_as_python_reads_them() {
        assert_eq!(unescape("a &amp; b"), "a & b");
        assert_eq!(unescape("&lt;&gt;&quot;&#39;&#x27;"), "<>\"''");
        assert_eq!(unescape("&ampfoo;"), "&foo;");
        assert_eq!(unescape("&notit;"), "\u{ac}it;");
        assert_eq!(unescape("&unknown; &"), "&unknown; &");
        assert_eq!(
            unescape("&#x80;&#0;&#xD800;&#x110000;&#1;"),
            "\u{20ac}\u{fffd}\u{fffd}\u{fffd}"
        );
        assert_eq!(unescape("&#65"), "A");
        assert_eq!(unescape("&#;&#x;&#xg;"), "&#;&#x;&#xg;");
    }

    #[test]
    fn escape_replaces_the_ampersand_first_and_both_kinds_of_quote() {
        assert_eq!(
            escape("<a href=\"x\">'&'</a>"),
            "&lt;a href=&quot;x&quot;&gt;&#x27;&amp;&#x27;&lt;/a&gt;"
        );
    }
}
