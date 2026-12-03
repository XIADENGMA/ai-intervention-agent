//! The rules of JavaScript that the old page code leans on.
//!
//! The old scripts call `trim`, `Number`, `String`, `toFixed`, `Math.round` and `for ... in`, and
//! their output depends on the exact rules of those calls. Rust has close cousins with other rules:
//! its white space set differs, its `{:.2}` rounds ties to even, and a float prints with a trailing
//! `.0`. This module holds the JavaScript rules once, so that every port module uses the same code.
//! `contract/vectors/ui_jscompat.json` is recorded from Node and checks each function here.
//!
//! Strings are Rust `str` here, so they never hold a lone surrogate. The browser boundary turns a
//! lone surrogate into U+FFFD. `utf16_len` and the other index helpers count UTF-16 code units,
//! because every caret offset and `length` of the old page is in code units.

use serde_json::{Map, Number, Value};

/// True for the characters that `String.prototype.trim` and the regex class `\s` accept.
///
/// ECMAScript lists tab, vertical tab, form feed, space, no-break space, the byte order mark and
/// the category Zs, plus the four line terminators. Rust's `char::is_whitespace` differs: it takes
/// U+0085 and leaves out U+FEFF.
pub fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\u{0009}'..='\u{000D}'
            | '\u{0020}'
            | '\u{00A0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200A}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202F}'
            | '\u{205F}'
            | '\u{3000}'
            | '\u{FEFF}'
    )
}

/// `text.trim()`.
pub fn trim(text: &str) -> &str {
    text.trim_matches(is_js_space)
}

/// `text.trimStart()`.
pub fn trim_start(text: &str) -> &str {
    text.trim_start_matches(is_js_space)
}

/// `text.trimEnd()`.
pub fn trim_end(text: &str) -> &str {
    text.trim_end_matches(is_js_space)
}

/// `text.length`: the number of UTF-16 code units.
pub fn utf16_len(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

/// `text.toLowerCase()`. Rust's `str::to_lowercase` follows the same Unicode rules, including the
/// final sigma. The vectors check it over every code point.
pub fn to_lower_case(text: &str) -> String {
    text.to_lowercase()
}

/// `text.toUpperCase()`. Rust's `str::to_uppercase` follows the same Unicode rules. The vectors
/// check it over every code point, which matters for `ı` and `ſ`, whose capitals are ASCII.
pub fn to_upper_case(text: &str) -> String {
    text.to_uppercase()
}

/// `String(number)`: the ECMAScript `Number::toString` with radix 10.
///
/// Rust prints `1e21` where JavaScript prints `1e+21`, and `100.0` where JavaScript prints `100`.
/// The digits come from Rust's shortest round trip form, which is the form that JavaScript asks
/// for, except when two candidates are equally close: JavaScript takes the even one and Rust the
/// upper one (see `shortest_digits`). Negative zero prints as `0`.
pub fn number_to_string(x: f64) -> String {
    if x.is_nan() {
        return "NaN".to_owned();
    }
    if x == 0.0 {
        return "0".to_owned();
    }
    if x.is_infinite() {
        return if x < 0.0 { "-Infinity" } else { "Infinity" }.to_owned();
    }
    let (sign, magnitude) = if x < 0.0 { ("-", -x) } else { ("", x) };
    let (digits, exponent) = shortest_digits(magnitude);
    let k = digits.len() as i32;
    // The value is 0.digits * 10^n.
    let n = exponent + 1;
    let body = if k <= n && n <= 21 {
        format!("{digits}{}", "0".repeat((n - k) as usize))
    } else if 0 < n && n <= 21 {
        format!("{}.{}", &digits[..n as usize], &digits[n as usize..])
    } else if -6 < n && n <= 0 {
        format!("0.{}{digits}", "0".repeat((-n) as usize))
    } else {
        let sign_e = if n - 1 < 0 { '-' } else { '+' };
        let power = (n - 1).abs();
        if k == 1 {
            format!("{digits}e{sign_e}{power}")
        } else {
            format!("{}.{}e{sign_e}{power}", &digits[..1], &digits[1..])
        }
    };
    format!("{sign}{body}")
}

/// The digits and the decimal exponent of the shortest text that reads back as `x`, as ECMAScript
/// picks them: the closest to `x` among the shortest, and the even one when two are equally close.
///
/// Rust's `{:e}` also gives the shortest and closest digits, but it takes the upper one of a tie.
/// This copy came from the `js` module of S2, which found the case with the recording `ui_js`:
/// `582310839090496.25` prints as `582310839090496.2`.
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
    (decimal_to_f64(&text) == x).then_some(lower)
}

/// `x.toFixed(digits)` for `digits` from 0 to 20.
///
/// JavaScript rounds the exact binary value and takes the larger result on a tie, so
/// `(0.5).toFixed(0)` is `"1"` and `(2.5).toFixed(0)` is `"3"`. Rust's `{:.0}` gives `"0"` and
/// `"2"`. From 1e21 on JavaScript falls back to `String(x)`. More than 20 digits is not supported
/// and is clamped, because the page asks for 0, 1 or 2.
pub fn to_fixed(x: f64, digits: usize) -> String {
    let digits = digits.min(20);
    if x.is_nan() {
        return "NaN".to_owned();
    }
    if x.abs() >= 1e21 {
        return number_to_string(x);
    }
    let negative = x < 0.0;
    let magnitude = x.abs();
    let mut text = match round_scaled(magnitude, digits) {
        Some(scaled) => {
            let mut text = scaled.to_string();
            if digits > 0 {
                if text.len() <= digits {
                    text = format!("{}{text}", "0".repeat(digits + 1 - text.len()));
                }
                let split = text.len() - digits;
                text.insert(split, '.');
            }
            text
        }
        // An integer value: nothing to round, and Rust prints the exact digits.
        None => {
            let mut text = format!("{magnitude:.0}");
            if digits > 0 {
                text.push('.');
                text.push_str(&"0".repeat(digits));
            }
            text
        }
    };
    // JavaScript keeps the sign of a negative number that rounds to zero. Only -0 has none.
    if negative && x != 0.0 {
        text.insert(0, '-');
    }
    text
}

/// `round_half_up(magnitude * 10^digits)` computed on the exact binary value, or `None` when the
/// value is an integer already.
fn round_scaled(magnitude: f64, digits: usize) -> Option<u128> {
    if magnitude == 0.0 {
        return Some(0);
    }
    let bits = magnitude.to_bits();
    let raw_exp = ((bits >> 52) & 0x7ff) as i32;
    let fraction = bits & ((1u64 << 52) - 1);
    let (mantissa, exp2) = if raw_exp == 0 {
        (fraction, -1074)
    } else {
        (fraction | (1u64 << 52), raw_exp - 1075)
    };
    if exp2 >= 0 {
        return None;
    }
    // mantissa < 2^53 and 10^digits <= 10^20 < 2^67, so the product is below 2^120.
    let product = u128::from(mantissa) * 10u128.pow(digits as u32);
    let shift = (-exp2) as u32;
    if shift >= 128 {
        return Some(0);
    }
    let half = 1u128 << (shift - 1);
    Some((product + half) >> shift)
}

/// `Math.round(x)`: round half toward positive infinity.
pub fn math_round(x: f64) -> f64 {
    if !x.is_finite() {
        return x;
    }
    // The result for -0.5 up to, but not including, zero is negative zero.
    if (-0.5..0.0).contains(&x) {
        return -0.0;
    }
    let floor = x.floor();
    if x - floor >= 0.5 { floor + 1.0 } else { floor }
}

/// `parseInt(text)` with no radix: leading white space, an optional sign, a `0x` prefix for hex,
/// then the digits that follow. Text without a digit is NaN. A digit run is rounded as
/// `Number(digits)` rounds it, and `-0` stays negative zero.
pub fn parse_int(text: &str) -> f64 {
    let rest = trim_start(text);
    let (negative, rest) = match rest.strip_prefix('-') {
        Some(tail) => (true, tail),
        None => (false, rest.strip_prefix('+').unwrap_or(rest)),
    };
    let (radix, digits) = match rest.strip_prefix("0x").or_else(|| rest.strip_prefix("0X")) {
        Some(tail) => (16, tail),
        None => (10, rest),
    };
    let end = digits
        .find(|c: char| !c.is_digit(radix))
        .unwrap_or(digits.len());
    let digits = &digits[..end];
    if digits.is_empty() {
        return f64::NAN;
    }
    let value = if radix == 10 {
        string_to_number(digits)
    } else {
        hex_digits_to_f64(digits)
    };
    if negative { -value } else { value }
}

/// The value of a run of hex digits, rounded to the nearest double with ties to even. The
/// specification asks for exactness here, so the digits are not summed as doubles.
fn hex_digits_to_f64(digits: &str) -> f64 {
    let bits: Vec<bool> = digits
        .chars()
        .flat_map(|c| {
            let digit = c.to_digit(16).unwrap_or(0);
            (0..4).rev().map(move |shift| (digit >> shift) & 1 == 1)
        })
        .collect();
    let Some(first) = bits.iter().position(|bit| *bit) else {
        return 0.0;
    };
    let significant = &bits[first..];
    let (head, rest) = significant.split_at(significant.len().min(53));
    let mut mantissa = head
        .iter()
        .fold(0u64, |sum, bit| (sum << 1) | u64::from(*bit));
    if let Some((&round, tail)) = rest.split_first() {
        // Round half to even: up when past half, or exactly half with an odd last bit.
        if round && (tail.iter().any(|bit| *bit) || mantissa & 1 == 1) {
            mantissa += 1;
        }
    }
    let shift = i32::try_from(rest.len()).unwrap_or(i32::MAX);
    // A mantissa of 2^53 is still exact, and a shift beyond 1023 gives infinity as it should.
    (mantissa as f64) * 2f64.powi(shift)
}

/// `Number(text)` for a string: the StringNumericLiteral rules.
///
/// The text is trimmed with the JavaScript white space set. Empty text is 0. Hex, octal and
/// binary literals have no sign. Decimal text allows a sign, `Infinity`, a leading or trailing
/// dot and an exponent. Digit separators and anything else give NaN.
pub fn string_to_number(text: &str) -> f64 {
    let text = trim(text);
    if text.is_empty() {
        return 0.0;
    }
    let radix_literal = |prefix: &[char], radix: u32| -> Option<f64> {
        let mut chars = text.chars();
        if chars.next() != Some('0') || !prefix.contains(&chars.next().unwrap_or('\0')) {
            return None;
        }
        let rest = &text[2..];
        if rest.is_empty() {
            return Some(f64::NAN);
        }
        let mut value: u128 = 0;
        let mut approx: f64 = 0.0;
        let mut exact = true;
        for c in rest.chars() {
            let Some(d) = c.to_digit(radix).filter(|_| c.is_ascii()) else {
                return Some(f64::NAN);
            };
            approx = approx * f64::from(radix) + f64::from(d);
            if exact {
                match value
                    .checked_mul(u128::from(radix))
                    .and_then(|v| v.checked_add(u128::from(d)))
                {
                    Some(v) => value = v,
                    None => exact = false,
                }
            }
        }
        Some(if exact { value as f64 } else { approx })
    };
    if let Some(n) = radix_literal(&['x', 'X'], 16)
        .or_else(|| radix_literal(&['o', 'O'], 8))
        .or_else(|| radix_literal(&['b', 'B'], 2))
    {
        return n;
    }
    let (negative, unsigned) = match text.as_bytes()[0] {
        b'-' => (true, &text[1..]),
        b'+' => (false, &text[1..]),
        _ => (false, text),
    };
    let magnitude = if unsigned == "Infinity" {
        f64::INFINITY
    } else if is_decimal_literal(unsigned) {
        decimal_to_f64(unsigned)
    } else {
        return f64::NAN;
    };
    if negative { -magnitude } else { magnitude }
}

/// The double nearest to a decimal literal that [`is_decimal_literal`] accepted, and infinity
/// for one past the range of a double. The nearest double is what `Number(text)` gives.
///
/// Rust's `str::parse::<f64>` would do the same, but it brings a table of 651 powers of five.
/// That table is 10 kB of the page after Brotli. `serde_json` is in the page already, and with
/// `float_roundtrip` it rounds each number to the nearest double, so the literal is written in the
/// grammar of JSON and handed to it. The grammar of JSON has no leading zeros, no `.5`, no `5.`
/// and no capital `E`. The tests compare the answers with the ones of `str::parse`.
fn decimal_to_f64(literal: &str) -> f64 {
    let (mantissa, exponent) = match literal.find(['e', 'E']) {
        Some(at) => (&literal[..at], &literal[at + 1..]),
        None => (literal, ""),
    };
    let (integer, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let integer = integer.trim_start_matches('0');
    let mut json = String::with_capacity(literal.len() + 2);
    json.push_str(if integer.is_empty() { "0" } else { integer });
    if !fraction.is_empty() {
        json.push('.');
        json.push_str(fraction);
    }
    if !exponent.is_empty() {
        json.push('e');
        json.push_str(exponent);
    }
    // The text is valid JSON, so the only error is a number past the range of a double.
    serde_json::from_str(&json).unwrap_or(f64::INFINITY)
}

/// StrUnsignedDecimalLiteral without `Infinity`: `1`, `1.`, `1.5`, `.5`, each with an optional
/// `e` or `E` exponent that has an optional sign and at least one digit.
fn is_decimal_literal(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut i = 0;
    let int_start = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    let int_digits = i - int_start;
    let mut frac_digits = 0;
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        let frac_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        frac_digits = i - frac_start;
    }
    if int_digits + frac_digits == 0 {
        return false;
    }
    if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
        i += 1;
        if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
            i += 1;
        }
        let exp_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == exp_start {
            return false;
        }
    }
    i == bytes.len()
}

/// A JavaScript value, as far as the page code can tell values apart.
///
/// `String(value)`, `Number(value)` and the truthiness test are what the old code asks of its
/// arguments. A plain object stays opaque, because only its type shows: it prints as
/// `[object Object]` and is not a number. The values of a JSON document convert with `From`.
#[derive(Debug, Clone, PartialEq)]
pub enum JsValue {
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<JsValue>),
    Object,
}

impl JsValue {
    /// `String(value)`.
    pub fn to_js_string(&self) -> String {
        match self {
            JsValue::Undefined => "undefined".to_owned(),
            JsValue::Null => "null".to_owned(),
            JsValue::Bool(b) => b.to_string(),
            JsValue::Number(n) => number_to_string(*n),
            JsValue::String(s) => s.clone(),
            // `Array.prototype.toString` joins with commas. A null or undefined item is empty.
            JsValue::Array(items) => items
                .iter()
                .map(|item| match item {
                    JsValue::Undefined | JsValue::Null => String::new(),
                    other => other.to_js_string(),
                })
                .collect::<Vec<_>>()
                .join(","),
            JsValue::Object => "[object Object]".to_owned(),
        }
    }

    /// `Number(value)`.
    pub fn to_number(&self) -> f64 {
        match self {
            JsValue::Undefined | JsValue::Object => f64::NAN,
            JsValue::Null => 0.0,
            JsValue::Bool(b) => f64::from(u8::from(*b)),
            JsValue::Number(n) => *n,
            JsValue::String(s) => string_to_number(s),
            JsValue::Array(_) => string_to_number(&self.to_js_string()),
        }
    }

    /// `Boolean(value)`: null, undefined, false, 0, NaN and the empty string are falsy.
    pub fn is_truthy(&self) -> bool {
        match self {
            JsValue::Undefined | JsValue::Null => false,
            JsValue::Bool(b) => *b,
            JsValue::Number(n) => *n != 0.0 && !n.is_nan(),
            JsValue::String(s) => !s.is_empty(),
            JsValue::Array(_) | JsValue::Object => true,
        }
    }

    /// `typeof value`, with `"object"` for null and arrays as JavaScript has it.
    pub fn type_of(&self) -> &'static str {
        match self {
            JsValue::Undefined => "undefined",
            JsValue::Bool(_) => "boolean",
            JsValue::Number(_) => "number",
            JsValue::String(_) => "string",
            JsValue::Null | JsValue::Array(_) | JsValue::Object => "object",
        }
    }

    pub fn is_nullish(&self) -> bool {
        matches!(self, JsValue::Undefined | JsValue::Null)
    }
}

impl From<&Value> for JsValue {
    fn from(value: &Value) -> Self {
        match value {
            Value::Null => JsValue::Null,
            Value::Bool(b) => JsValue::Bool(*b),
            Value::Number(n) => JsValue::Number(n.as_f64().unwrap_or(f64::NAN)),
            Value::String(s) => JsValue::String(s.clone()),
            Value::Array(items) => JsValue::Array(items.iter().map(JsValue::from).collect()),
            Value::Object(_) => JsValue::Object,
        }
    }
}

impl From<&str> for JsValue {
    fn from(text: &str) -> Self {
        JsValue::String(text.to_owned())
    }
}

impl From<String> for JsValue {
    fn from(text: String) -> Self {
        JsValue::String(text)
    }
}

impl From<bool> for JsValue {
    fn from(flag: bool) -> Self {
        JsValue::Bool(flag)
    }
}

impl From<f64> for JsValue {
    fn from(n: f64) -> Self {
        JsValue::Number(n)
    }
}

impl From<i64> for JsValue {
    fn from(n: i64) -> Self {
        JsValue::Number(n as f64)
    }
}

impl From<u64> for JsValue {
    fn from(n: u64) -> Self {
        JsValue::Number(n as f64)
    }
}

impl From<u32> for JsValue {
    fn from(n: u32) -> Self {
        JsValue::Number(f64::from(n))
    }
}

impl From<usize> for JsValue {
    fn from(n: usize) -> Self {
        JsValue::Number(n as f64)
    }
}

/// The JSON number for a double, or `Null` when it is not finite, which is what
/// `JSON.stringify` writes for NaN and the infinities.
pub fn json_number(x: f64) -> Value {
    Number::from_f64(x).map_or(Value::Null, Value::Number)
}

/// The text that `JSON.stringify` writes for a number: the digits of `String(x)`, and `null`
/// when `x` is not finite. A writer that builds a document by hand uses this, because
/// `serde_json` prints `1700000000000.0` and `1e21` where JavaScript prints `1700000000000` and
/// `1e+21`.
pub fn json_number_text(x: f64) -> String {
    if x.is_finite() {
        number_to_string(x)
    } else {
        "null".to_owned()
    }
}

/// `encodeURIComponent(text)`: every byte of the UTF-8 text becomes `%XX` except the letters, the
/// digits and `- _ . ! ~ * ' ( )`. A Rust string holds no lone surrogate, so the call never
/// fails, where the JavaScript call throws for one.
pub fn encode_uri_component(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for &byte in text.as_bytes() {
        if byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            )
        {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Is `key` an array index in the ECMAScript sense: a canonical decimal integer below 2^32 - 1?
/// An object lists such keys first, in ascending order.
pub fn array_index(key: &str) -> Option<u32> {
    let bytes = key.as_bytes();
    if bytes.is_empty() || bytes.len() > 10 {
        return None;
    }
    if bytes[0] == b'0' {
        return (bytes.len() == 1).then_some(0);
    }
    if !bytes.iter().all(u8::is_ascii_digit) {
        return None;
    }
    key.parse::<u64>()
        .ok()
        .filter(|&n| n < u64::from(u32::MAX))
        .map(|n| n as u32)
}

/// The order in which `for ... in` and `JSON.stringify` visit the own keys of a plain object that
/// got these keys in this order: array index keys first, ascending, then the others in the order
/// of insertion.
pub fn js_key_order<'a, I>(keys: I) -> Vec<&'a str>
where
    I: IntoIterator<Item = &'a str>,
{
    let mut indexed: Vec<(u32, &str)> = Vec::new();
    let mut named: Vec<&str> = Vec::new();
    for key in keys {
        match array_index(key) {
            Some(n) => indexed.push((n, key)),
            None => named.push(key),
        }
    }
    indexed.sort_by_key(|(n, _)| *n);
    indexed
        .into_iter()
        .map(|(_, key)| key)
        .chain(named)
        .collect()
}

/// The entries of a JSON object in the order that JavaScript visits them.
pub fn js_entries(map: &Map<String, Value>) -> Vec<(&String, &Value)> {
    js_key_order(map.keys().map(String::as_str))
        .into_iter()
        .filter_map(|key| map.get_key_value(key))
        .collect()
}

/// `JSON.parse(text)`, as far as `serde_json` allows.
///
/// `JSON.stringify` writes a lone surrogate as `\ud800`, and `JSON.parse` reads it back. The
/// parser of `serde_json` refuses it. Such a text is read again with every lone surrogate escape
/// replaced by `\ufffd`, which is also what the browser boundary does to a lone surrogate.
/// Numbers beyond the range of a double are still an error here, where JavaScript gives Infinity.
pub fn parse_json(text: &str) -> Result<Value, serde_json::Error> {
    match serde_json::from_str(text) {
        Ok(value) => Ok(value),
        Err(first) => {
            let fixed = replace_lone_surrogate_escapes(text);
            if fixed == text {
                return Err(first);
            }
            serde_json::from_str(&fixed)
        }
    }
}

/// Replace `\uD800` to `\uDFFF` escapes that do not form a valid pair by `\ufffd`.
fn replace_lone_surrogate_escapes(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let hex4 = |at: usize| -> Option<u32> {
        let digits = bytes.get(at..at + 4)?;
        if !digits.iter().all(u8::is_ascii_hexdigit) {
            return None;
        }
        u32::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok()
    };
    let is_low = |unit: u32| (0xDC00..=0xDFFF).contains(&unit);
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            let unit = if bytes[i + 1] == b'u' {
                hex4(i + 2)
            } else {
                None
            };
            match unit {
                Some(unit) if (0xD800..=0xDBFF).contains(&unit) => {
                    let pair = bytes.get(i + 6) == Some(&b'\\')
                        && bytes.get(i + 7) == Some(&b'u')
                        && hex4(i + 8).is_some_and(is_low);
                    if pair {
                        out.push_str(&text[i..i + 12]);
                        i += 12;
                    } else {
                        out.push_str("\\ufffd");
                        i += 6;
                    }
                }
                Some(unit) if is_low(unit) => {
                    out.push_str("\\ufffd");
                    i += 6;
                }
                Some(_) => {
                    out.push_str(&text[i..i + 6]);
                    i += 6;
                }
                // Any other escape: copy the backslash and the escaped character.
                None => {
                    let width = text[i + 1..].chars().next().map_or(1, char::len_utf8);
                    out.push_str(&text[i..i + 1 + width]);
                    i += 1 + width;
                }
            }
            continue;
        }
        let width = text[i..].chars().next().map_or(1, char::len_utf8);
        out.push_str(&text[i..i + width]);
        i += width;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trim_uses_the_javascript_set() {
        assert_eq!(trim("\u{feff} a \u{2028}"), "a");
        assert_eq!(trim("\u{85}a\u{85}"), "\u{85}a\u{85}");
        assert_eq!(trim("\u{1c}a"), "\u{1c}a");
    }

    #[test]
    fn numbers_print_the_javascript_way() {
        assert_eq!(number_to_string(100.0), "100");
        assert_eq!(number_to_string(1e21), "1e+21");
        assert_eq!(number_to_string(1.5e-7), "1.5e-7");
        assert_eq!(number_to_string(-0.0), "0");
        assert_eq!(number_to_string(0.000001), "0.000001");
        assert_eq!(
            number_to_string(123456789012345680000.0),
            "123456789012345680000"
        );
    }

    #[test]
    fn uri_components_keep_the_unreserved_set_and_escape_the_rest_in_upper_case_hex() {
        assert_eq!(encode_uri_component("AZaz09-_.!~*'()"), "AZaz09-_.!~*'()");
        assert_eq!(
            encode_uri_component("a b/c?d=e&f#g"),
            "a%20b%2Fc%3Fd%3De%26f%23g"
        );
        assert_eq!(encode_uri_component("中"), "%E4%B8%AD");
        assert_eq!(encode_uri_component("é😀"), "%C3%A9%F0%9F%98%80");
        assert_eq!(encode_uri_component(""), "");
        assert_eq!(encode_uri_component("%"), "%25");
    }

    #[test]
    fn to_fixed_rounds_a_tie_up() {
        assert_eq!(to_fixed(0.5, 0), "1");
        assert_eq!(to_fixed(2.5, 0), "3");
        assert_eq!(to_fixed(10.125, 2), "10.13");
        assert_eq!(to_fixed(1.005, 2), "1.00");
        assert_eq!(to_fixed(-1.5, 0), "-2");
        assert_eq!(to_fixed(0.0, 2), "0.00");
        assert_eq!(to_fixed(5.0, 1), "5.0");
    }

    #[test]
    fn strings_become_numbers_by_the_javascript_rules() {
        assert_eq!(string_to_number("  12  "), 12.0);
        assert_eq!(string_to_number(""), 0.0);
        assert_eq!(string_to_number("0x1f"), 31.0);
        assert!(string_to_number("-0x1f").is_nan());
        assert!(string_to_number("1_0").is_nan());
        assert_eq!(string_to_number("-Infinity"), f64::NEG_INFINITY);
        assert_eq!(string_to_number("1."), 1.0);
        assert_eq!(string_to_number(".5e1"), 5.0);
        assert!(string_to_number(".").is_nan());
    }

    /// `decimal_to_f64` replaced `str::parse::<f64>`, so every answer must be the one of
    /// `str::parse`: the literals that sit on the edges of the range, the ties between two doubles
    /// and the long digit runs, and then forty thousand literals made from random bits.
    #[test]
    fn decimal_literals_round_to_the_double_that_rust_parses() {
        fn same(literal: &str) {
            let expected: f64 = literal.parse().expect("Rust reads the literal");
            let got = decimal_to_f64(literal);
            assert_eq!(
                got.to_bits(),
                expected.to_bits(),
                "{literal}: {got:?} != {expected:?}"
            );
        }
        let edges = [
            "0",
            "0.0",
            ".0",
            "0.",
            "000",
            "007",
            "1.",
            ".5",
            "5e-1",
            "1E5",
            "1e+5",
            "1e005",
            "0e99999999999999999999",
            "1e99999999999999999999",
            "1e-99999999999999999999",
            "9007199254740993",
            "9007199254740992.5",
            "18446744073709551615",
            "18446744073709551616",
            "123456789012345678901234567890",
            "0.1",
            "4.35",
            "582310839090496.25",
            "2.2250738585072011e-308",
            "2.2250738585072014e-308",
            "4.9406564584124654e-324",
            "2.4703282292062327e-324",
            "2.4703282292062328e-324",
            "1.7976931348623157e308",
            "1.7976931348623158e308",
            "1.7976931348623159e308",
            "1e309",
            "1e-400",
        ];
        for literal in edges {
            same(literal);
        }
        assert_eq!(string_to_number("1e309"), f64::INFINITY);
        assert_eq!(string_to_number("-1e309"), f64::NEG_INFINITY);
        assert_eq!(string_to_number("1e-400").to_bits(), 0.0f64.to_bits());

        // A xorshift generator, so that a failure repeats.
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..20_000 {
            let value = f64::from_bits(next());
            if !value.is_finite() {
                continue;
            }
            let value = value.abs();
            same(&format!("{value:e}"));
            same(&format!("{value:.25e}"));
        }
        for _ in 0..20_000 {
            let bits = next();
            let integer = bits % 10u64.pow((bits >> 60) as u32 % 19 + 1);
            let fraction = next() % 10u64.pow((next() >> 60) as u32 % 19 + 1);
            let exponent = (next() % 700) as i32 - 350;
            same(&format!("{integer}.{fraction}e{exponent}"));
        }
    }

    #[test]
    fn integer_keys_come_first() {
        let keys = ["b", "10", "a", "2", "01", "4294967295"];
        assert_eq!(
            js_key_order(keys),
            vec!["2", "10", "b", "a", "01", "4294967295"]
        );
    }

    #[test]
    fn lone_surrogate_escapes_are_replaced() {
        let value = parse_json(r#"{"a":"x\ud800y\udc00z\ud83d\ude00"}"#).expect("parse");
        assert_eq!(value["a"], "x\u{fffd}y\u{fffd}z\u{1f600}");
    }

    // These five tests came from the copy of the rules in `js.rs`, which was deleted.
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
            let got = math_round(input);
            assert_eq!(got, want, "Math.round({input})");
            assert_eq!(
                got.is_sign_negative(),
                want.is_sign_negative(),
                "sign of Math.round({input})"
            );
        }
        assert!(math_round(f64::NAN).is_nan());
        assert_eq!(math_round(f64::INFINITY), f64::INFINITY);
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
    fn encoding_keeps_the_marks_that_the_function_keeps() {
        assert_eq!(encode_uri_component("12"), "12");
        assert_eq!(encode_uri_component("a b&c=d/é"), "a%20b%26c%3Dd%2F%C3%A9");
        assert_eq!(encode_uri_component("-_.!~*'()"), "-_.!~*'()");
        assert_eq!(encode_uri_component("😀"), "%F0%9F%98%80");
    }

    #[test]
    fn trimming_strips_what_the_engine_strips() {
        assert_eq!(trim("\u{feff} a b \u{2028}"), "a b");
        assert_eq!(trim("\u{85}a\u{85}"), "\u{85}a\u{85}");
        assert_eq!(trim("\u{180e}a"), "\u{180e}a");
        assert_eq!(trim(" \t\n"), "");
    }
}
