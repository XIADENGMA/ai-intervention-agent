//! The byte counter of the answer box. Port of `feedback_char_counter.js`.
//!
//! The counter measures the answer the way the server's limit does: in UTF-8 bytes, with every
//! line break counted as CR LF, because that is how a browser puts a text field in a multipart
//! body. The limit is the server's own, written on the counter as `data-max-bytes`.

use crate::intl::NumberFormat;
use crate::jscompat;

pub const TARGET_ID: &str = "feedback-text";
pub const COUNTER_ID: &str = "feedback-char-counter";
/// From this share of the limit the label shows "used / limit" and turns amber.
pub const WARN_PERCENT: u64 = 80;
pub const WARN_CLASS: &str = "warn";
pub const DANGER_CLASS: &str = "danger";
pub const LIMIT_ATTRIBUTE: &str = "data-max-bytes";
pub const I18N_KEY: &str = "feedback.byteCounter";

/// `Number.MAX_SAFE_INTEGER`.
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

/// The bytes the text takes in the request: UTF-8, and every line break (LF, CR LF or CR) as
/// CR LF. A lone surrogate has no UTF-8 form and is sent as U+FFFD, three bytes, which is the size
/// of the U+FFFD that a Rust `str` holds in its place. So this gives the page's count for a string
/// that crossed the browser boundary.
pub fn wire_bytes(text: &str) -> u64 {
    let mut bytes = 0u64;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\n' => bytes += 2,
            '\r' => {
                bytes += 2;
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
            }
            other => bytes += other.len_utf8() as u64,
        }
    }
    bytes
}

/// The same count over UTF-16 code units, the way the old loop reads `charCodeAt`. It sees a lone
/// surrogate, and counts it as three bytes.
pub fn wire_bytes_utf16(units: &[u16]) -> u64 {
    let mut bytes = 0u64;
    let length = units.len();
    let mut i = 0;
    while i < length {
        let unit = units[i];
        if unit < 0x80 {
            if unit == 10 {
                bytes += 2;
            } else if unit == 13 {
                bytes += 2;
                if i + 1 < length && units[i + 1] == 10 {
                    i += 1;
                }
            } else {
                bytes += 1;
            }
        } else if unit < 0x800 {
            bytes += 2;
        } else if (0xD800..=0xDBFF).contains(&unit)
            && i + 1 < length
            && (units[i + 1] & 0xFC00) == 0xDC00
        {
            bytes += 4;
            i += 1;
        } else {
            bytes += 3;
        }
        i += 1;
    }
    bytes
}

/// The limit that the server wrote on the counter, or `None`: nothing written, or not a whole
/// number above zero that a JavaScript number holds exactly.
pub fn read_limit(raw: Option<&str>) -> Option<u64> {
    let trimmed = jscompat::trim(raw?);
    if trimmed.is_empty() || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let limit = jscompat::string_to_number(trimmed);
    // `Number.isSafeInteger(limit) && limit > 0`. Digits only, so the value is whole already.
    (limit.is_finite() && limit > 0.0 && limit <= MAX_SAFE_INTEGER).then_some(limit as u64)
}

/// Is `bytes` at or above 80 percent of the limit? The old code multiplies doubles, and above
/// 2^53 the products round. The same f64 arithmetic gives the same answer.
pub fn near_limit(bytes: u64, limit: Option<u64>) -> bool {
    match limit {
        Some(limit) => (bytes as f64) * 100.0 >= (limit as f64) * (WARN_PERCENT as f64),
        None => false,
    }
}

/// How the counter looks for a number of bytes against the limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Normal,
    Warn,
    Danger,
}

impl Level {
    /// The CSS class of the level, if any.
    pub fn class(self) -> Option<&'static str> {
        match self {
            Level::Normal => None,
            Level::Warn => Some(WARN_CLASS),
            Level::Danger => Some(DANGER_CLASS),
        }
    }
}

/// The server refuses a field of more than the limit, and takes exactly the limit.
pub fn level(bytes: u64, limit: Option<u64>) -> Level {
    match limit {
        None => Level::Normal,
        Some(limit) if bytes > limit => Level::Danger,
        Some(_) if near_limit(bytes, limit) => Level::Warn,
        Some(_) => Level::Normal,
    }
}

/// `new Intl.NumberFormat().format(count)` in the default locale. Without `Intl`, or when it
/// throws, the plain number.
pub fn format_count(count: f64, numbers: &dyn NumberFormat) -> String {
    numbers
        .format(None, count)
        .unwrap_or_else(|| jscompat::number_to_string(count))
}

/// The size part of the label: `used` below the warning level, `used / limit` from it.
pub fn size_text(bytes: u64, limit: Option<u64>, numbers: &dyn NumberFormat) -> String {
    match limit {
        Some(limit) if near_limit(bytes, Some(limit)) => format!(
            "{} / {}",
            format_count(bytes as f64, numbers),
            format_count(limit as f64, numbers)
        ),
        _ => format_count(bytes as f64, numbers),
    }
}

/// The label text. The translation of `feedback.byteCounter` is used when it is a non-empty
/// string and not the key itself. Otherwise the page falls back to `{{size}} bytes`.
pub fn label(size: &str, translated: Option<&str>) -> String {
    match translated {
        Some(text) if !text.is_empty() && text != I18N_KEY => text.to_owned(),
        _ => format!("{size} bytes"),
    }
}

/// What `updateCounter` writes on the counter element.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CounterView {
    /// The measured bytes, which `updateCounter` returns.
    pub bytes: u64,
    /// The `hidden` property of the counter.
    pub hidden: bool,
    /// The `textContent` of the counter.
    pub text: String,
    /// The class to set. The old code removes both classes first.
    pub level: Level,
}

/// `updateCounter`: measure the trimmed text, read the limit, and say what to show.
///
/// `limit_attribute` is the value of `data-max-bytes`. `translate` receives the size text and
/// gives what the page translator returns for `feedback.byteCounter` with `{ size }`, or `None`
/// when there is no translator, it throws, or it returns something else than a string.
pub fn counter_view(
    value: &str,
    limit_attribute: Option<&str>,
    numbers: &dyn NumberFormat,
    translate: &dyn Fn(&str) -> Option<String>,
) -> CounterView {
    // `submitFeedback` sends the trimmed text, so that is what is measured.
    let bytes = wire_bytes(jscompat::trim(value));
    if bytes == 0 {
        return CounterView {
            bytes: 0,
            hidden: true,
            text: String::new(),
            level: Level::Normal,
        };
    }
    let limit = read_limit(limit_attribute);
    let size = size_text(bytes, limit, numbers);
    let translated = translate(&size);
    CounterView {
        bytes,
        hidden: false,
        text: label(&size, translated.as_deref()),
        level: level(bytes, limit),
    }
}
