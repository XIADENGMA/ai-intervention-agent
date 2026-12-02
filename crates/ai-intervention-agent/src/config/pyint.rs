//! `int(text)` of Python for a `str`.

use crate::pycompat::{decimal_digit, is_space};

/// `int(text)`. `None` is `ValueError`.
///
/// CPython turns white space into spaces and decimal digits of any script into ASCII digits,
/// then reads an optional sign and digits that may be joined by single underscores. White space
/// is allowed around the number and not between the sign and the digits. A number too big for
/// `i128` stops at the limit, which is far outside any range that a setting has.
pub fn parse_int(text: &str) -> Option<i128> {
    let mapped: String = text
        .chars()
        .map(|c| {
            if u32::from(c) < 127 {
                c
            } else if is_space(c) {
                ' '
            } else if let Some(digit) = decimal_digit(c) {
                char::from(b'0' + digit)
            } else {
                '?'
            }
        })
        .collect();
    let trimmed = mapped.trim_matches([' ', '\t', '\n', '\u{0b}', '\u{0c}', '\r']);
    let (negative, digits) = match trimmed.as_bytes().first()? {
        b'-' => (true, &trimmed[1..]),
        b'+' => (false, &trimmed[1..]),
        _ => (false, trimmed),
    };
    let mut value: i128 = 0;
    let mut previous = '_';
    for c in digits.chars() {
        if c == '_' {
            if previous == '_' {
                return None;
            }
        } else if let Some(digit) = c.to_digit(10).filter(|_| c.is_ascii_digit()) {
            value = value
                .checked_mul(10)
                .and_then(|v| v.checked_add(i128::from(digit)))
                .unwrap_or(i128::MAX);
        } else {
            return None;
        }
        previous = c;
    }
    if previous == '_' {
        return None;
    }
    Some(if negative { -value } else { value })
}
