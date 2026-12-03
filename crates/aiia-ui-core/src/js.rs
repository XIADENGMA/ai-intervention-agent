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

// The rules that `jscompat` also had are kept there, once: `Math.round`, the white space set,
// `Number(text)`, `String(number)`, `encodeURIComponent`, `trim` and `text.length`. `jscompat`
// replays the recording `ui_jscompat` over them. The names stay here for the callers of this
// module, and the tests of the old copies moved to `jscompat`.
pub use crate::jscompat::{
    encode_uri_component, is_js_space as is_space, math_round as round, number_to_string,
    string_to_number, trim, utf16_len,
};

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
    fn a_time_in_base_36_matches_to_string() {
        assert_eq!(integer_to_base36(0), "0");
        assert_eq!(integer_to_base36(35), "z");
        assert_eq!(integer_to_base36(36), "10");
        assert_eq!(integer_to_base36(1_700_000_000_000), "loyw3v28");
        assert_eq!(integer_to_base36(-36), "-10");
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
