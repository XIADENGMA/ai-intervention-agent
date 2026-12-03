//! Python's text and number rules, where the port must give the same answer.
//!
//! Rust's standard library is close to Python's but not equal. `str.split()` splits on more
//! characters than `str::split_whitespace`. `float()` accepts underscores and non-ASCII digits.
//! `str(float)` has its own exponent rules. Settings and request fields pass through these
//! rules in the Python code, so the Rust code calls the functions here instead of the standard
//! ones. Tests compare each function with recorded Python output for every code point.

use unicode_general_category::{GeneralCategory, get_general_category};

/// `str.isspace()` for one character.
///
/// This is wider than `char::is_whitespace`. It includes U+001C to U+001F.
pub fn is_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n'
            | '\u{0b}'
            | '\u{0c}'
            | '\r'
            | '\u{1c}'..='\u{1f}'
            | ' '
            | '\u{85}'
            | '\u{a0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200a}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
    )
}

/// `str.split()` with no argument: the pieces between runs of white space, none empty.
pub fn split_whitespace(text: &str) -> impl Iterator<Item = &str> {
    text.split(is_space).filter(|piece| !piece.is_empty())
}

/// `str.strip()` with no argument.
pub fn strip(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// `str.rstrip()` with no argument.
pub fn rstrip(text: &str) -> &str {
    text.trim_end_matches(is_space)
}

/// `str.capitalize()` for the characters that settings keys use: the first character in upper
/// case, the rest in lower case.
pub fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first
            .to_uppercase()
            .chain(chars.flat_map(char::to_lowercase))
            .collect(),
        None => String::new(),
    }
}

/// The value of a decimal digit (category Nd) in any script, such as the Arabic-Indic `٣`.
///
/// Every run of Nd characters is made of groups of ten that start at zero, so the value is
/// the distance from the start of the run, modulo ten.
pub fn decimal_digit(c: char) -> Option<u8> {
    fn is_nd(code: u32) -> bool {
        char::from_u32(code)
            .is_some_and(|c| get_general_category(c) == GeneralCategory::DecimalNumber)
    }
    if !is_nd(c as u32) {
        return None;
    }
    let mut start = c as u32;
    while start > 0 && is_nd(start - 1) {
        start -= 1;
    }
    Some(((c as u32 - start) % 10) as u8)
}

/// `float(text)` for a `str`. `None` is Python's `ValueError`.
///
/// The result can be infinite or NaN, as in Python (`"1e999"` is infinity).
pub fn float_from_str(text: &str) -> Option<f64> {
    // CPython copies the characters below U+007F. From there up it turns white space into
    // spaces and decimal digits into ASCII digits, and any other character becomes `?`, which
    // no number contains. So U+001F inside the text stays and fails the parse.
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
    // An underscore must sit between two ASCII digits.
    let mut digits_only = String::with_capacity(trimmed.len());
    let mut previous = '\0';
    for c in trimmed.chars() {
        if c == '_' {
            if !previous.is_ascii_digit() {
                return None;
            }
        } else {
            if previous == '_' && !c.is_ascii_digit() {
                return None;
            }
            digits_only.push(c);
        }
        previous = c;
    }
    if previous == '_' {
        return None;
    }
    digits_only.parse::<f64>().ok()
}

/// `repr(float)`, which is also `str(float)`: `1.0`, `0.0001`, `1e-05`, `1e+16`, `inf`, `nan`.
pub fn float_repr(value: f64) -> String {
    if value.is_nan() {
        return "nan".into();
    }
    if value.is_infinite() {
        return if value > 0.0 { "inf" } else { "-inf" }.into();
    }
    if value == 0.0 {
        return if value.is_sign_negative() {
            "-0.0"
        } else {
            "0.0"
        }
        .into();
    }
    let scientific = shortest_scientific(value.abs());
    let (mantissa, exponent) = scientific
        .split_once('e')
        .expect("`{:e}` always has an exponent");
    let exponent: i32 = exponent.parse().expect("the exponent is an integer");
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let point = exponent + 1;
    let sign = if value < 0.0 { "-" } else { "" };
    let body = if point > 16 || point <= -4 {
        let exp = point - 1;
        let tail = if digits.len() > 1 {
            format!(".{}", &digits[1..])
        } else {
            String::new()
        };
        format!(
            "{}{tail}e{}{:02}",
            &digits[..1],
            if exp < 0 { '-' } else { '+' },
            exp.abs()
        )
    } else if point <= 0 {
        format!("0.{}{digits}", "0".repeat(point.unsigned_abs() as usize))
    } else if point as usize >= digits.len() {
        format!("{digits}{}.0", "0".repeat(point as usize - digits.len()))
    } else {
        format!(
            "{}.{}",
            &digits[..point as usize],
            &digits[point as usize..]
        )
    };
    format!("{sign}{body}")
}

/// The shortest digits that read back as `value`, in the form of `{:e}`, with Python's choice
/// when two candidates of that length are equally near.
///
/// Rust and Python both find the shortest digit string that reads back as the same double. When
/// two such strings of the same length lie exactly as far from the double, Rust takes the higher
/// digit and Python takes the even one. This happens for a double from 2^50 to 2^53 that ends in
/// `.25` or `.75`: `1119282487916495.25` is `...2` in Python and `...3` in Rust. The digits that
/// are correctly rounded to the same length break such a tie to the even digit, so they are used
/// whenever they read back as `value`.
fn shortest_scientific(value: f64) -> String {
    let shortest = format!("{value:e}");
    let digits = shortest.split_once('e').map_or(0, |(mantissa, _)| {
        mantissa.chars().filter(char::is_ascii_digit).count()
    });
    if digits < 2 {
        return shortest;
    }
    let rounded = format!("{:.*e}", digits - 1, value);
    if rounded != shortest && rounded.parse::<f64>() == Ok(value) {
        rounded
    } else {
        shortest
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tie_between_two_shortest_digits_goes_to_the_even_digit() {
        // Python: repr(1119282487916495.25) == '1119282487916495.2' and
        // repr(1119282487916495.75) == '1119282487916495.8'.
        let whole = 1_119_282_487_916_495_f64;
        assert_eq!(float_repr(whole + 0.25), "1119282487916495.2");
        assert_eq!(float_repr(whole + 0.75), "1119282487916495.8");
        assert_eq!(float_repr(-(whole + 0.25)), "-1119282487916495.2");
    }

    #[test]
    fn white_space_is_wider_than_the_standard_library_set() {
        assert!(is_space('\u{1c}'));
        assert!(!'\u{1c}'.is_whitespace());
        assert!(!is_space('\u{200b}'));
        assert_eq!(
            split_whitespace(" a\u{1c}b \u{3000}c ").collect::<Vec<_>>(),
            ["a", "b", "c"]
        );
    }

    #[test]
    fn floats_follow_cpython() {
        assert_eq!(float_from_str(" 1_000.5 "), Some(1000.5));
        assert_eq!(float_from_str("١٢"), Some(12.0));
        assert_eq!(float_from_str("1__0"), None);
        assert_eq!(float_from_str("_1"), None);
        assert_eq!(float_from_str("1_"), None);
        assert_eq!(float_from_str("0x10"), None);
        assert_eq!(float_from_str("1e999"), Some(f64::INFINITY));
        assert!(float_from_str("-NaN").is_some_and(f64::is_nan));
    }

    #[test]
    fn float_text_matches_repr() {
        for (value, text) in [
            (1.0, "1.0"),
            (0.5, "0.5"),
            (-3.7, "-3.7"),
            (1e10, "10000000000.0"),
            (1e15, "1000000000000000.0"),
            (1e16, "1e+16"),
            (1e300, "1e+300"),
            (0.0001, "0.0001"),
            (0.00001, "1e-05"),
            (-0.0, "-0.0"),
            (123456789012345680.0, "1.2345678901234568e+17"),
        ] {
            assert_eq!(float_repr(value), text, "{value:e}");
        }
    }
}
