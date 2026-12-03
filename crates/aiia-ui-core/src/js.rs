//! The JavaScript conversions that the page rules depend on.
//!
//! The old page reads numbers and text out of messages, storage and timers with `Number(x)`,
//! `Math.round`, `String(x)` and `encodeURIComponent`. Rust has near twins of these with other
//! rules, so a plain port would give other answers for odd input: half a unit rounds the other way
//! for negative numbers, `"0x10"` is a number, `" 12 "` is a number, `""` is zero and `"1_0"` is
//! not. Each function here follows the ECMAScript rule and is checked against recorded answers of
//! the real engine.

use std::cmp::Ordering;

use serde_json::Value;

/// `Math.round`: the nearest integer, and the one closer to +infinity when two are equally near.
pub fn round(x: f64) -> f64 {
    if !x.is_finite() || x == x.trunc() {
        return x;
    }
    let floor = x.floor();
    let rounded = if x - floor >= 0.5 { floor + 1.0 } else { floor };
    if rounded == 0.0 && x < 0.0 {
        -0.0
    } else {
        rounded
    }
}

/// The characters that `Number("...")` trims: the white space and line terminators of ECMAScript.
/// They are also the ones that `\s` matches and `trim()` strips.
pub fn is_space(c: char) -> bool {
    matches!(
        c,
        '\u{0009}'
            | '\u{000A}'
            | '\u{000B}'
            | '\u{000C}'
            | '\u{000D}'
            | '\u{0020}'
            | '\u{00A0}'
            | '\u{1680}'
            | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}

/// `Number(text)` for a string: trimmed, empty is zero, decimal with an optional sign, `Infinity`,
/// or an unsigned `0x`, `0o` or `0b` literal. Everything else is NaN.
pub fn string_to_number(text: &str) -> f64 {
    let trimmed = text.trim_matches(is_space);
    if trimmed.is_empty() {
        return 0.0;
    }
    if let Some((radix, digits)) = radix_literal(trimmed) {
        return radix_value(digits, radix);
    }
    let (negative, body) = match trimmed.as_bytes()[0] {
        b'-' => (true, &trimmed[1..]),
        b'+' => (false, &trimmed[1..]),
        _ => (false, trimmed),
    };
    let magnitude = if body == "Infinity" {
        f64::INFINITY
    } else if is_decimal_literal(body) {
        body.parse::<f64>().unwrap_or(f64::NAN)
    } else {
        return f64::NAN;
    };
    if negative { -magnitude } else { magnitude }
}

fn radix_literal(text: &str) -> Option<(u32, &str)> {
    let bytes = text.as_bytes();
    if bytes.len() < 3 || bytes[0] != b'0' {
        return None;
    }
    let radix = match bytes[1] {
        b'x' | b'X' => 16,
        b'o' | b'O' => 8,
        b'b' | b'B' => 2,
        _ => return None,
    };
    Some((radix, &text[2..]))
}

fn radix_value(digits: &str, radix: u32) -> f64 {
    if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
        return f64::NAN;
    }
    match u128::from_str_radix(digits, radix) {
        Ok(value) => value as f64,
        Err(_) => digits
            .chars()
            .filter_map(|c| c.to_digit(radix))
            .fold(0.0, |acc, d| acc * f64::from(radix) + f64::from(d)),
    }
}

/// `digits [. digits] [exp]`, `. digits [exp]` where `exp` is `e` or `E`, an optional sign and
/// digits. The digits are ASCII only, and there are no separators.
fn is_decimal_literal(body: &str) -> bool {
    let bytes = body.as_bytes();
    let mut i = 0;
    let digits = |i: &mut usize| {
        let start = *i;
        while *i < bytes.len() && bytes[*i].is_ascii_digit() {
            *i += 1;
        }
        *i - start
    };
    let whole = digits(&mut i);
    let mut fraction = 0;
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        fraction = digits(&mut i);
    }
    if whole == 0 && fraction == 0 {
        return false;
    }
    if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
        i += 1;
        if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
            i += 1;
        }
        if digits(&mut i) == 0 {
            return false;
        }
    }
    i == bytes.len()
}

/// `String(number)`: the shortest text that reads back as the same number, with the exponent
/// form outside 1e-6 to 1e21.
pub fn number_to_string(x: f64) -> String {
    if x.is_nan() {
        return "NaN".to_owned();
    }
    if x == 0.0 {
        return "0".to_owned();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity" } else { "-Infinity" }.to_owned();
    }
    let sign = if x < 0.0 { "-" } else { "" };
    let (digits, exponent) = shortest_digits(x.abs());
    let k = digits.len() as i32;
    let n = exponent + 1;
    let body = if k <= n && n <= 21 {
        format!("{digits}{}", "0".repeat((n - k) as usize))
    } else if 0 < n && n <= 21 {
        format!("{}.{}", &digits[..n as usize], &digits[n as usize..])
    } else if -6 < n && n <= 0 {
        format!("0.{}{digits}", "0".repeat((-n) as usize))
    } else {
        let e = n - 1;
        let exp = format!("e{}{}", if e < 0 { '-' } else { '+' }, e.abs());
        if k == 1 {
            format!("{digits}{exp}")
        } else {
            format!("{}.{}{exp}", &digits[..1], &digits[1..])
        }
    };
    format!("{sign}{body}")
}

/// The digits and the decimal exponent of the shortest text that reads back as `x`, as ECMAScript
/// picks them: the closest to `x` among the shortest, and the even one when two are equally close.
///
/// Rust's `{:e}` also gives the shortest and closest digits, but it takes the upper one of a tie.
fn shortest_digits(x: f64) -> (String, i32) {
    let scientific = format!("{x:e}");
    let (mantissa, exponent) = scientific
        .split_once('e')
        .unwrap_or((scientific.as_str(), "0"));
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let exponent: i32 = exponent.parse().unwrap_or(0);
    match even_neighbour_of_tie(x, &digits, exponent) {
        Some(even) => (even, exponent),
        None => (digits, exponent),
    }
}

/// When `digits` end in an odd digit, the lower neighbour with one less in the last place may be
/// exactly as close to `x`. That is so when `x` is exactly half way between them, which shows in
/// its exact expansion as the lower digits followed by a 5 and then only zeros. The neighbour
/// wins if it reads back as `x`.
fn even_neighbour_of_tie(x: f64, digits: &str, exponent: i32) -> Option<String> {
    let bytes = digits.as_bytes();
    let last = *bytes.last()?;
    if bytes.len() < 2 || (last - b'0').is_multiple_of(2) {
        return None;
    }
    let mut lower = digits[..digits.len() - 1].to_owned();
    lower.push(char::from(last - 1));
    let exact = format!("{x:.799e}");
    let exact_digits: String = exact
        .split_once('e')
        .map_or("", |(mantissa, _)| mantissa)
        .chars()
        .filter(|c| *c != '.')
        .collect();
    let (head, tail) = exact_digits.split_at(lower.len().min(exact_digits.len()));
    let is_tie = head == lower && tail.starts_with('5') && tail[1..].bytes().all(|b| b == b'0');
    if !is_tie {
        return None;
    }
    let text = format!("{}.{}e{exponent}", &lower[..1], &lower[1..]);
    (text.parse::<f64>().ok() == Some(x)).then_some(lower)
}

/// `number.toString(36)` for an integer, as the page writes the time into a client id.
pub fn integer_to_base36(value: i64) -> String {
    if value == 0 {
        return "0".to_owned();
    }
    let mut rest = value.unsigned_abs();
    let mut out = Vec::new();
    while rest > 0 {
        out.push(char::from_digit((rest % 36) as u32, 36).unwrap_or('0'));
        rest /= 36;
    }
    if value < 0 {
        out.push('-');
    }
    out.iter().rev().collect()
}

/// The digits after the point of `fraction.toString(36)`, for a number in `[0, 1)`.
///
/// V8 shifts the fraction up one digit at a time in double arithmetic. The first digits are the
/// ones that a page keeps, so the loop stops after `count` digits or when the fraction is spent.
pub fn fraction_base36_digits(fraction: f64, count: usize) -> String {
    let mut out = String::new();
    let mut rest = fraction;
    while rest > 0.0 && out.len() < count {
        rest *= 36.0;
        let digit = rest as u32;
        out.push(char::from_digit(digit.min(35), 36).unwrap_or('0'));
        rest -= f64::from(digit);
    }
    out
}

/// `encodeURIComponent`: every byte except letters, digits and `-_.!~*'()` becomes `%XX`.
pub fn encode_uri_component(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Whether JavaScript counts a JSON value as true in `if (value)`.
pub fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// `String(value)` for a value that came out of `JSON.parse`.
pub fn to_js_string(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => number_to_string(number.as_f64().unwrap_or(f64::NAN)),
        Value::String(text) => text.clone(),
        Value::Array(items) => items
            .iter()
            .map(|item| match item {
                Value::Null => String::new(),
                other => to_js_string(other),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_owned(),
    }
}

/// `a < b` and `a > b` on strings compare UTF-16 code units, not code points. The two differ for
/// a character above U+FFFF against one between U+E000 and U+FFFF.
pub fn compare_utf16(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// `text.trim()`. It strips the same characters as `Number(text)`. Rust's `str::trim` differs: it
/// keeps U+FEFF and strips U+0085.
pub fn trim(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// `Math.max(a, b)`: NaN wins, and `+0` is larger than `-0`. `f64::max` ignores a NaN instead.
pub fn max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == b {
        if a.is_sign_negative() { b } else { a }
    } else if a > b {
        a
    } else {
        b
    }
}

/// The number of UTF-16 code units of a string, which is what `text.length` counts.
pub fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// `text.substring(0, units)` as a browser shows it. A cut through the middle of a surrogate pair
/// leaves half a character, and the browser draws half a character as U+FFFD, so this returns that.
pub fn prefix_utf16(text: &str, units: usize) -> String {
    let taken: Vec<u16> = text.encode_utf16().take(units).collect();
    String::from_utf16_lossy(&taken)
}

/// Whether a property name is an array index: a canonical number from 0 to 2^32 - 2.
fn is_array_index(key: &str) -> bool {
    let bytes = key.as_bytes();
    if bytes.is_empty() || bytes.len() > 10 || !bytes.iter().all(u8::is_ascii_digit) {
        return false;
    }
    if bytes.len() > 1 && bytes[0] == b'0' {
        return false;
    }
    key.parse::<u64>()
        .is_ok_and(|value| value < u64::from(u32::MAX))
}

/// A JavaScript object used as a map from text to values, with the order of `for (k in obj)`:
/// the array indices first, smallest first, then every other key in the order it was added.
/// Writing a key that exists keeps its place. Deleting a key and writing it again moves it to the end.
#[derive(Debug, Clone)]
pub struct KeyedMap<V> {
    items: Vec<(String, V)>,
}

impl<V> Default for KeyedMap<V> {
    fn default() -> Self {
        Self { items: Vec::new() }
    }
}

impl<V> KeyedMap<V> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn contains_key(&self, key: &str) -> bool {
        self.items.iter().any(|(name, _)| name == key)
    }

    pub fn get(&self, key: &str) -> Option<&V> {
        self.items
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value)
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut V> {
        self.items
            .iter_mut()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value)
    }

    pub fn insert(&mut self, key: &str, value: V) {
        match self.items.iter_mut().find(|(name, _)| name == key) {
            Some((_, slot)) => *slot = value,
            None => self.items.push((key.to_owned(), value)),
        }
    }

    pub fn remove(&mut self, key: &str) -> Option<V> {
        let index = self.items.iter().position(|(name, _)| name == key)?;
        Some(self.items.remove(index).1)
    }

    /// The keys in the order that `for...in` and `Object.keys` give them.
    pub fn keys(&self) -> Vec<String> {
        let mut indices: Vec<(u32, &str)> = self
            .items
            .iter()
            .filter(|(name, _)| is_array_index(name))
            .filter_map(|(name, _)| name.parse::<u32>().ok().map(|n| (n, name.as_str())))
            .collect();
        indices.sort_by_key(|(number, _)| *number);
        let named = self
            .items
            .iter()
            .map(|(name, _)| name.as_str())
            .filter(|name| !is_array_index(name));
        indices
            .into_iter()
            .map(|(_, name)| name)
            .chain(named)
            .map(str::to_owned)
            .collect()
    }

    /// The entries in key order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &V)> {
        let order = self.keys();
        order.into_iter().filter_map(move |key| {
            self.items
                .iter()
                .find(|(name, _)| *name == key)
                .map(|(name, value)| (name.as_str(), value))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rounding_goes_up_at_a_half_for_every_sign() {
        let cases = [
            (0.5, 1.0),
            (1.5, 2.0),
            (2.5, 3.0),
            (-0.5, -0.0),
            (-1.5, -1.0),
            (-2.5, -2.0),
            (0.49999999999999994, 0.0),
            (-0.2, -0.0),
            (3399.9999999999995, 3400.0),
        ];
        for (input, want) in cases {
            let got = round(input);
            assert_eq!(got, want, "round({input})");
            assert_eq!(
                got.is_sign_negative(),
                want.is_sign_negative(),
                "sign of round({input})"
            );
        }
        assert!(round(f64::NAN).is_nan());
        assert_eq!(round(f64::INFINITY), f64::INFINITY);
    }

    #[test]
    fn numbers_read_from_text_by_the_rules_of_the_engine() {
        let numbers = [
            ("", 0.0),
            ("  ", 0.0),
            ("12", 12.0),
            (" 12\n", 12.0),
            ("\u{a0}7\u{3000}", 7.0),
            ("+5", 5.0),
            ("-5", -5.0),
            ("1.", 1.0),
            (".5", 0.5),
            ("1e3", 1000.0),
            ("1E-2", 0.01),
            ("0x10", 16.0),
            ("0XfF", 255.0),
            ("0o17", 15.0),
            ("0b101", 5.0),
            ("Infinity", f64::INFINITY),
            ("-Infinity", f64::NEG_INFINITY),
            ("007", 7.0),
        ];
        for (text, want) in numbers {
            assert_eq!(string_to_number(text), want, "Number({text:?})");
        }
        let not_numbers = [
            "abc", "1_0", "1 2", ".", "e5", "1e", "+", "-0x10", "0x", "0b2", "inf", "infinity",
            "nan", "NaN", "Infinit", "١٢", "1,5", "--1", "0x1g", "1e+",
        ];
        for text in not_numbers {
            assert!(
                string_to_number(text).is_nan(),
                "Number({text:?}) must be NaN"
            );
        }
        assert!(string_to_number("-0").is_sign_negative());
    }

    #[test]
    fn numbers_print_the_way_the_engine_prints_them() {
        let cases = [
            (0.0, "0"),
            (-0.0, "0"),
            (1.0, "1"),
            (-1.5, "-1.5"),
            (0.1, "0.1"),
            (100.0, "100"),
            (1e21, "1e+21"),
            (1e20, "100000000000000000000"),
            (123456789012345680000.0, "123456789012345680000"),
            (1.5e-7, "1.5e-7"),
            (0.000001, "0.000001"),
            (0.0000001, "1e-7"),
            (5e-324, "5e-324"),
            (1.7976931348623157e308, "1.7976931348623157e+308"),
            (f64::NAN, "NaN"),
            (f64::INFINITY, "Infinity"),
            (f64::NEG_INFINITY, "-Infinity"),
            (3400.0, "3400"),
            (0.30000000000000004, "0.30000000000000004"),
            (582_310_839_090_496.0 + 0.25, "582310839090496.2"),
            (582_310_839_090_496.0 + 0.75, "582310839090496.8"),
        ];
        for (number, want) in cases {
            assert_eq!(number_to_string(number), want, "String({number:?})");
        }
    }

    #[test]
    fn a_time_in_base_36_matches_to_string() {
        assert_eq!(integer_to_base36(0), "0");
        assert_eq!(integer_to_base36(35), "z");
        assert_eq!(integer_to_base36(36), "10");
        assert_eq!(integer_to_base36(1_700_000_000_000), "loyw3v28");
        assert_eq!(integer_to_base36(-36), "-10");
    }

    #[test]
    fn encoding_keeps_the_marks_that_the_function_keeps() {
        assert_eq!(encode_uri_component("12"), "12");
        assert_eq!(encode_uri_component("a b&c=d/é"), "a%20b%26c%3Dd%2F%C3%A9");
        assert_eq!(encode_uri_component("-_.!~*'()"), "-_.!~*'()");
        assert_eq!(encode_uri_component("😀"), "%F0%9F%98%80");
    }

    #[test]
    fn truth_and_text_follow_the_rules_of_the_language() {
        let truthy_cases = [
            json!(true),
            json!(1),
            json!(-1),
            json!("0"),
            json!(" "),
            json!([]),
            json!({}),
            json!(0.5),
        ];
        for value in truthy_cases {
            assert!(truthy(&value), "{value} is true");
        }
        let falsy_cases = [
            json!(null),
            json!(false),
            json!(0),
            json!(0.0),
            json!(-0.0),
            json!(""),
        ];
        for value in falsy_cases {
            assert!(!truthy(&value), "{value} is false");
        }
        assert_eq!(to_js_string(&json!(null)), "null");
        assert_eq!(to_js_string(&json!([1, [2, null, 3], "x"])), "1,2,,3,x");
        assert_eq!(to_js_string(&json!({"a": 1})), "[object Object]");
        assert_eq!(to_js_string(&json!(1.0)), "1");
        assert_eq!(to_js_string(&json!(1e21)), "1e+21");
    }

    #[test]
    fn strings_compare_by_utf16_units() {
        assert_eq!(compare_utf16("a", "b"), Ordering::Less);
        assert_eq!(compare_utf16("tab-1", "tab-1"), Ordering::Equal);
        // U+FF5E is one unit 0xFF5E. U+1F600 is the pair 0xD83D 0xDE00, which sorts below it.
        assert_eq!(compare_utf16("\u{1F600}", "\u{FF5E}"), Ordering::Less);
        assert_eq!("\u{1F600}".cmp("\u{FF5E}"), Ordering::Greater);
    }

    #[test]
    fn trimming_strips_what_the_engine_strips() {
        assert_eq!(trim("\u{feff} a b \u{2028}"), "a b");
        assert_eq!(trim("\u{85}a\u{85}"), "\u{85}a\u{85}");
        assert_eq!(trim("\u{180e}a"), "\u{180e}a");
        assert_eq!(trim(" \t\n"), "");
    }

    #[test]
    fn the_larger_of_two_numbers_follows_the_rules_of_the_language() {
        assert!(max(0.0, f64::NAN).is_nan());
        assert!(max(f64::NAN, 0.0).is_nan());
        assert!(max(0.0, -0.0).is_sign_positive());
        assert!(max(-0.0, 0.0).is_sign_positive());
        assert_eq!(max(0.0, -3.0), 0.0);
        assert_eq!(max(0.0, 2.5), 2.5);
        assert_eq!(max(f64::NEG_INFINITY, f64::INFINITY), f64::INFINITY);
    }

    #[test]
    fn a_cut_through_a_pair_gives_the_replacement_sign() {
        assert_eq!(utf16_len("a\u{1F600}"), 3);
        assert_eq!(prefix_utf16("a\u{1F600}b", 2), "a\u{FFFD}");
        assert_eq!(prefix_utf16("a\u{1F600}b", 3), "a\u{1F600}");
        assert_eq!(prefix_utf16("abc", 11), "abc");
    }

    #[test]
    fn keys_come_out_with_the_indices_first() {
        let mut map = KeyedMap::new();
        for key in ["b", "10", "a", "2", "01", "4294967295", "4294967294", "-1"] {
            map.insert(key, key.len());
        }
        assert_eq!(
            map.keys(),
            ["2", "10", "4294967294", "b", "a", "01", "4294967295", "-1"]
        );
        map.insert("b", 9);
        assert_eq!(map.get("b"), Some(&9));
        assert_eq!(map.remove("a"), Some(1));
        map.insert("a", 5);
        assert_eq!(
            map.keys(),
            ["2", "10", "4294967294", "b", "01", "4294967295", "-1", "a"]
        );
        assert_eq!(map.iter().count(), 8);
    }

    #[test]
    fn the_digits_of_a_fraction_come_out_one_by_one() {
        assert_eq!(fraction_base36_digits(0.5, 8), "i");
        assert_eq!(fraction_base36_digits(0.0, 8), "");
        assert_eq!(fraction_base36_digits(0.25, 8), "9");
        assert_eq!(fraction_base36_digits(0.123456789, 8).len(), 8);
    }
}
