//! The rules of `formatRelativeFromNow`, `formatRelativeTime`, `formatList` and `wrapBidi` that do
//! not need `Intl`: how a distance in time becomes a number and a unit, and what the page writes
//! when the browser has no `Intl.RelativeTimeFormat` or `Intl.ListFormat`.
//!
//! The web layer calls `Intl` for the texts. Dates, `Intl.DateTimeFormat` and the options of
//! `formatNumber` stay there too, because they are the browser's work.

use crate::jscompat::{self, JsValue};

/// The first strong isolate. `wrap_bidi` puts it in front of a text.
pub const FSI: char = '\u{2068}';
/// The pop directional isolate. `wrap_bidi` puts it after a text.
pub const PDI: char = '\u{2069}';

/// The number and the unit of `formatRelativeFromNow`, for a target that lies `diff_ms`
/// milliseconds from now (negative for the past).
///
/// Under 45 seconds the unit is seconds, then minutes up to 45 minutes, hours up to 22 hours,
/// days up to 26 days, months up to 330 days, and years after that. A month is 30 days and a year
/// is 365. The value is rounded, and the sign stays when the value is zero, so a moment in the
/// past that rounds to zero gives negative zero, as it does in the old code. A distance that is
/// not a finite number gives zero seconds.
pub fn relative_from_now(diff_ms: f64) -> (f64, &'static str) {
    if !diff_ms.is_finite() {
        return (0.0, "second");
    }
    let abs_sec = diff_ms.abs() / 1000.0;
    let sign = if diff_ms < 0.0 { -1.0 } else { 1.0 };
    let (amount, unit) = if abs_sec < 45.0 {
        (abs_sec, "second")
    } else if abs_sec < 2700.0 {
        (abs_sec / 60.0, "minute")
    } else if abs_sec < 79200.0 {
        (abs_sec / 3600.0, "hour")
    } else if abs_sec < 2_246_400.0 {
        (abs_sec / 86400.0, "day")
    } else if abs_sec < 28_512_000.0 {
        (abs_sec / 2_592_000.0, "month")
    } else {
        (abs_sec / 31_536_000.0, "year")
    };
    (sign * jscompat::math_round(amount), unit)
}

/// The number that `formatRelativeTime` hands to `Intl.RelativeTimeFormat`: a number that is not
/// finite becomes zero.
pub fn relative_time_number(value: f64) -> f64 {
    if value.is_finite() { value } else { 0.0 }
}

/// What `formatRelativeTime` writes without `Intl.RelativeTimeFormat`: `3 minutes`, `1 day`, `-5
/// seconds`. The unit gets an `s` unless the number is 1 or -1.
pub fn relative_time_text(value: f64, unit: &str) -> String {
    let n = relative_time_number(value);
    let plural = if n.abs() == 1.0 { "" } else { "s" };
    format!("{} {unit}{plural}", jscompat::number_to_string(n))
}

/// What `formatList` writes without `Intl.ListFormat`. The items are joined with `, ` and the last
/// one comes after ` and `, with no comma in front of it. A language that starts with `zh` uses
/// the Chinese comma and the word for and, with no spaces.
pub fn list_text(values: &[JsValue], lang: &str) -> String {
    let items: Vec<String> = values.iter().map(JsValue::to_js_string).collect();
    let Some((last, head)) = items.split_last() else {
        return String::new();
    };
    if head.is_empty() {
        return last.clone();
    }
    let zh = lang.len() >= 2 && lang.as_bytes()[..2].eq_ignore_ascii_case(b"zh");
    let (separator, conjunction) = if zh {
        ("\u{3001}", "\u{548c}")
    } else {
        (", ", " and ")
    };
    format!("{}{conjunction}{last}", head.join(separator))
}

/// Port of `wrapBidi`: the text inside a first strong isolate and a pop directional isolate, so
/// that it keeps its direction in a line of the other direction. `undefined`, `null` and the empty
/// text give the empty text. A text that is already wrapped stays as it is.
pub fn wrap_bidi(value: &JsValue) -> String {
    if value.is_nullish() {
        return String::new();
    }
    let text = value.to_js_string();
    if text.is_empty() {
        return String::new();
    }
    let mut chars = text.chars();
    let first = chars.next();
    let last = chars.next_back();
    if first == Some(FSI) && last == Some(PDI) {
        return text;
    }
    format!("{FSI}{text}{PDI}")
}
