//! Optional Bark push parameters: allowed values, normalizers, and the code that writes them into
//! a request body. Port of `bark_options.py`.
//!
//! Each setting has the type that the Bark iOS app reads. `level`, `volume`, `call` and
//! `isArchive` are read as strings there, so they are sent as strings. A `ttl` of zero or less
//! makes the app drop the push, so zero means "do not send". `volume` only counts at level
//! `critical`. The whole push must fit in 4096 bytes of APNs payload, and bark-server does not
//! check, so `markdown` is cut to the bytes that are left.
//!
//! Every default means "send nothing extra". With all defaults the request body is the same
//! as before these settings existed.
//!
//! The functions take loosely typed JSON values on purpose. A value can come from the config
//! file, from a REST call, or from a hand-edited TOML file, and each one must fall back to the
//! default instead of failing.

use serde::Serialize;
use serde_json::{Map, Number, Value};

use crate::config::NotificationConfig;
use crate::pycompat::{self, float_from_str, float_repr};

pub const BARK_LEVELS: [&str; 5] = ["default", "active", "timeSensitive", "passive", "critical"];
pub const BARK_ARCHIVE_MODES: [&str; 3] = ["default", "always", "never"];

pub const BARK_LEVEL_DEFAULT: &str = "default";
pub const BARK_IS_ARCHIVE_DEFAULT: &str = "default";
pub const BARK_VOLUME_MIN: i64 = 0;
pub const BARK_VOLUME_MAX: i64 = 10;
pub const BARK_VOLUME_DEFAULT: i64 = 5;
/// One year in seconds. A longer keep time means nothing for a push that someone waits on.
pub const BARK_TTL_MAX: i64 = 31_536_000;
/// The longest `subtitle` or `group`, in characters. Each one takes one line in the alert.
pub const BARK_LINE_MAX: usize = 100;
pub const BARK_IMAGE_MAX: usize = 2048;
/// Byte budget for the request body, measured by [`payload_size`]. APNs allows 4096. The `aps`
/// wrapper that the server adds takes about 150 bytes. The rest is left for later fields.
pub const BARK_PAYLOAD_BUDGET: usize = 3500;
/// The most characters of full text that the MCP process hands to the Bark channel for
/// `markdown`. The channel then cuts by bytes.
pub const BARK_FULL_MESSAGE_MAX: usize = 4000;
/// The event metadata key that holds the full text for `markdown`. Only present when
/// `bark_markdown` is on.
pub const BARK_FULL_MESSAGE_KEY: &str = "full_message";

const ELLIPSIS: &str = "…";
const TRUE_WORDS: [&str; 5] = ["1", "true", "yes", "y", "on"];
const FALSE_WORDS: [&str; 5] = ["0", "false", "no", "n", "off"];

/// The setting keys, in the order of `BARK_OPTION_DEFAULTS` in Python.
pub const OPTION_KEYS: [&str; 11] = [
    "bark_level",
    "bark_volume",
    "bark_sound",
    "bark_call",
    "bark_group",
    "bark_is_archive",
    "bark_ttl",
    "bark_subtitle",
    "bark_image",
    "bark_markdown",
    "bark_retract",
];

/// A string stays as it is, a number becomes its text, and anything else is empty.
fn as_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number_text(number),
        _ => String::new(),
    }
}

/// `str(number)`.
fn number_text(number: &Number) -> String {
    if let Some(int) = number.as_i64() {
        int.to_string()
    } else if let Some(int) = number.as_u64() {
        int.to_string()
    } else {
        float_repr(number.as_f64().unwrap_or_default())
    }
}

/// A finite number, from a number or a numeric string. Booleans, non-numbers and `inf`/`nan`
/// give `None`, and the caller then uses the default.
fn number(value: &Value) -> Option<f64> {
    let parsed = match value {
        Value::Number(number) => number.as_f64()?,
        Value::String(text) => float_from_str(pycompat::strip(text))?,
        _ => return None,
    };
    parsed.is_finite().then_some(parsed)
}

/// The on/off value of a setting: a boolean as it is, a number is on unless zero, a string is
/// on for `1`, `true`, `yes`, `y`, `on`, and everything else is off.
pub fn as_flag(value: &Value) -> bool {
    match value {
        Value::Bool(on) => *on,
        Value::Number(number) => number.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
        Value::String(text) => TRUE_WORDS.contains(&lower(pycompat::strip(text)).as_str()),
        _ => false,
    }
}

fn lower(text: &str) -> String {
    text.to_lowercase()
}

/// One of [`BARK_LEVELS`], in any case. Blank is `default`. Unknown is `None`.
fn parse_level(value: &Value) -> Option<&'static str> {
    let folded = lower(pycompat::strip(&as_text(value)));
    if folded.is_empty() {
        return Some(BARK_LEVEL_DEFAULT);
    }
    BARK_LEVELS.into_iter().find(|level| lower(level) == folded)
}

/// `default`, `always` or `never`. Booleans and the true and false words work too.
fn parse_is_archive(value: &Value) -> Option<&'static str> {
    if let Value::Bool(on) = value {
        return Some(if *on { "always" } else { "never" });
    }
    let folded = lower(pycompat::strip(&as_text(value)));
    if folded.is_empty() {
        return Some(BARK_IS_ARCHIVE_DEFAULT);
    }
    if let Some(mode) = BARK_ARCHIVE_MODES.into_iter().find(|mode| *mode == folded) {
        return Some(mode);
    }
    if TRUE_WORDS.contains(&folded.as_str()) {
        Some("always")
    } else if FALSE_WORDS.contains(&folded.as_str()) {
        Some("never")
    } else {
        None
    }
}

/// A sound name: starts with a letter or digit, then letters, digits and `._-`, at most 64
/// characters. Blank is empty. Anything else is `None`.
fn parse_sound(value: &Value) -> Option<String> {
    let text = as_text(value);
    let text = pycompat::strip(&text);
    if text.is_empty() {
        return Some(String::new());
    }
    let mut chars = text.chars();
    let first_ok = chars.next().is_some_and(|c| c.is_ascii_alphanumeric());
    let rest_ok = chars.clone().count() <= 63
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    (first_ok && rest_ok).then(|| text.to_owned())
}

/// Python's `re.IGNORECASE` also lets `ſ` (U+017F) stand for `s`.
fn is_s(c: char) -> bool {
    matches!(c, 's' | 'S' | '\u{17f}')
}

/// `^https?://\S+$` with the ignore-case flag.
fn is_image_url(text: &str) -> bool {
    let mut chars = text.chars();
    for expected in ['h', 't', 't', 'p'] {
        if chars
            .next()
            .is_none_or(|c| c.to_ascii_lowercase() != expected)
        {
            return false;
        }
    }
    let mut rest = chars.as_str();
    if let Some(after) = rest.strip_prefix(is_s) {
        rest = after;
    }
    let Some(rest) = rest.strip_prefix("://") else {
        return false;
    };
    !rest.is_empty() && !rest.chars().any(pycompat::is_space)
}

/// An `http://` or `https://` address with no white space, at most 2048 characters. Blank is
/// empty. Anything else is `None`.
fn parse_image(value: &Value) -> Option<String> {
    let text = as_text(value);
    let text = pycompat::strip(&text);
    if text.is_empty() {
        return Some(String::new());
    }
    (text.chars().count() <= BARK_IMAGE_MAX && is_image_url(text)).then(|| text.to_owned())
}

/// The level. An unknown value becomes `default`, so a typo in the config file cannot spoil
/// the whole section.
pub fn normalize_bark_level(value: &Value) -> String {
    parse_level(value).unwrap_or(BARK_LEVEL_DEFAULT).to_owned()
}

/// The archive mode. An unknown value becomes `default`.
pub fn normalize_bark_is_archive(value: &Value) -> String {
    parse_is_archive(value)
        .unwrap_or(BARK_IS_ARCHIVE_DEFAULT)
        .to_owned()
}

/// An integer clamped to 0 to 10. A value that is not a number gives 5.
pub fn normalize_bark_volume(value: &Value) -> i64 {
    match number(value) {
        None => BARK_VOLUME_DEFAULT,
        Some(n) => n
            .trunc()
            .clamp(BARK_VOLUME_MIN as f64, BARK_VOLUME_MAX as f64) as i64,
    }
}

/// Seconds, at most one year. Zero, negative and non-numbers give 0, which means "do not send".
pub fn normalize_bark_ttl(value: &Value) -> i64 {
    match number(value) {
        Some(n) if n > 0.0 => n.trunc().min(BARK_TTL_MAX as f64) as i64,
        _ => 0,
    }
}

/// One line of text: runs of white space become one space, control characters go, and the
/// result is cut to `limit` characters.
pub fn normalize_bark_line(value: &Value, limit: usize) -> String {
    let text = as_text(value);
    let folded = pycompat::split_whitespace(&text)
        .collect::<Vec<_>>()
        .join(" ");
    let clean: String = folded
        .chars()
        .filter(|c| !c.is_control())
        .take(limit)
        .collect();
    pycompat::rstrip(&clean).to_owned()
}

/// A sound name. An invalid one becomes empty, so nothing is sent.
pub fn normalize_bark_sound(value: &Value) -> String {
    parse_sound(value).unwrap_or_default()
}

/// An image address. An invalid one becomes empty, so nothing is sent.
pub fn normalize_bark_image(value: &Value) -> String {
    parse_image(value).unwrap_or_default()
}

/// The default of a setting, as the config file stores it.
pub fn default_option(key: &str) -> Option<Value> {
    Some(match key {
        "bark_level" => Value::from(BARK_LEVEL_DEFAULT),
        "bark_volume" => Value::from(BARK_VOLUME_DEFAULT),
        "bark_sound" | "bark_group" | "bark_subtitle" | "bark_image" => Value::from(""),
        "bark_call" | "bark_markdown" | "bark_retract" => Value::from(false),
        "bark_is_archive" => Value::from(BARK_IS_ARCHIVE_DEFAULT),
        "bark_ttl" => Value::from(0),
        _ => return None,
    })
}

/// Normalize the value of setting `key`. `None` when `key` is not a Bark setting.
pub fn normalize_option(key: &str, value: &Value) -> Option<Value> {
    Some(match key {
        "bark_level" => Value::from(normalize_bark_level(value)),
        "bark_volume" => Value::from(normalize_bark_volume(value)),
        "bark_sound" => Value::from(normalize_bark_sound(value)),
        "bark_call" | "bark_markdown" | "bark_retract" => Value::from(as_flag(value)),
        "bark_group" | "bark_subtitle" => Value::from(normalize_bark_line(value, BARK_LINE_MAX)),
        "bark_is_archive" => Value::from(normalize_bark_is_archive(value)),
        "bark_ttl" => Value::from(normalize_bark_ttl(value)),
        "bark_image" => Value::from(normalize_bark_image(value)),
        _ => return None,
    })
}

/// A setting name as the settings page sends it: letters after an underscore are capitalized
/// and the underscore goes, so `bark_device_key` becomes `barkDeviceKey`.
pub fn camel_case_name(key: &str) -> String {
    let mut parts = key.split('_');
    let head = parts.next().unwrap_or_default().to_owned();
    parts.fold(head, |mut name, part| {
        name.push_str(&pycompat::capitalize(part));
        name
    })
}

/// Settings of one kind that cannot be read, and that a REST caller must hear about as a 400.
fn readable(name: &str, value: &Value) -> bool {
    let is_scalar = matches!(value, Value::Bool(_) | Value::Number(_) | Value::String(_));
    match name {
        "bark_volume" | "bark_ttl" => number(value).is_some(),
        "bark_call" | "bark_markdown" | "bark_retract" => is_scalar,
        "bark_is_archive" => is_scalar && parse_is_archive(value).is_some(),
        "bark_level" => value.is_string() && parse_level(value).is_some(),
        "bark_sound" => value.is_string() && parse_sound(value).is_some(),
        "bark_image" => value.is_string() && parse_image(value).is_some(),
        "bark_group" | "bark_subtitle" => value.is_string(),
        _ => true,
    }
}

/// The names in `values` that hold a value that cannot be read. `null` counts as not given.
///
/// A REST caller gets a 400 with the field names, not a quiet success. A typo like `critial`
/// would otherwise be stored as `default` and the user would wonder why nothing rang. The same
/// typo in the config file falls back to the default through the `normalize_*` functions.
/// Names that are not Bark settings pass.
pub fn unusable_option_fields(values: &Map<String, Value>) -> Vec<String> {
    values
        .iter()
        .filter(|(name, value)| !value.is_null() && !readable(name, value))
        .map(|(name, _)| name.clone())
        .collect()
}

/// A config object that has Bark settings. The typed config implements it, and so does a plain
/// JSON map, which the REST routes and the tests use.
pub trait Settings {
    /// The raw value of `key`, or `None` when the object has no such field.
    fn setting(&self, key: &str) -> Option<Value>;
}

impl Settings for Map<String, Value> {
    fn setting(&self, key: &str) -> Option<Value> {
        self.get(key).cloned()
    }
}

impl Settings for NotificationConfig {
    fn setting(&self, key: &str) -> Option<Value> {
        Some(match key {
            "bark_level" => Value::from(self.bark_level.as_str()),
            "bark_volume" => Value::from(self.bark_volume),
            "bark_sound" => Value::from(self.bark_sound.as_str()),
            "bark_call" => Value::from(self.bark_call),
            "bark_group" => Value::from(self.bark_group.as_str()),
            "bark_is_archive" => Value::from(self.bark_is_archive.as_str()),
            "bark_ttl" => Value::from(self.bark_ttl),
            "bark_subtitle" => Value::from(self.bark_subtitle.as_str()),
            "bark_image" => Value::from(self.bark_image.as_str()),
            "bark_markdown" => Value::from(self.bark_markdown),
            "bark_retract" => Value::from(self.bark_retract),
            _ => return None,
        })
    }
}

/// The normalized value of setting `key`. A missing field gives the default.
fn setting(config: &impl Settings, key: &str) -> Value {
    let raw = config
        .setting(key)
        .or_else(|| default_option(key))
        .unwrap_or(Value::Null);
    normalize_option(key, &raw).unwrap_or(raw)
}

/// `(config key, Bark parameter name)` in the order that the parameters are written.
const PARAMETERS: [(&str, &str); 8] = [
    ("bark_level", "level"),
    ("bark_sound", "sound"),
    ("bark_call", "call"),
    ("bark_group", "group"),
    ("bark_is_archive", "isArchive"),
    ("bark_ttl", "ttl"),
    ("bark_subtitle", "subtitle"),
    ("bark_image", "image"),
];

/// The value to send for a normalized setting, or `None` to leave the parameter out.
fn wire_value(key: &str, normalized: Value) -> Option<Value> {
    match key {
        "bark_level" => (normalized.as_str() != Some(BARK_LEVEL_DEFAULT)).then_some(normalized),
        "bark_is_archive" => match normalized.as_str() {
            Some("always") => Some(Value::from("1")),
            Some("never") => Some(Value::from("0")),
            _ => None,
        },
        "bark_call" => (normalized == Value::Bool(true)).then(|| Value::from("1")),
        "bark_ttl" => normalized
            .as_i64()
            .filter(|seconds| *seconds != 0)
            .map(Value::from),
        _ => normalized
            .as_str()
            .is_some_and(|text| !text.is_empty())
            .then_some(normalized),
    }
}

/// The Bark parameters that the settings add to each push. Empty when all are default.
pub fn payload_options(config: &impl Settings) -> Map<String, Value> {
    let mut options = Map::new();
    for (key, parameter) in PARAMETERS {
        if let Some(value) = wire_value(key, setting(config, key)) {
            options.insert(parameter.to_owned(), value);
        }
    }
    options
}

/// The size in bytes of `value` as bark-server writes it (worst case).
///
/// Python's compact JSON escapes only quotes, backslashes and control characters. Go's encoder
/// also escapes `<`, `>`, `&`, U+2028 and U+2029 as six bytes. The other characters are the
/// same in both.
pub fn encoded_size<T: Serialize + ?Sized>(value: &T) -> usize {
    let dumped = serde_json::to_string(value).unwrap_or_default();
    let extra: usize = dumped
        .chars()
        .map(|c| match c {
            '<' | '>' | '&' => 5,
            '\u{2028}' | '\u{2029}' => 3,
            _ => 0,
        })
        .sum();
    dumped.len() + extra
}

/// Bytes that the fields in `bark_data` take in the APNs body, without the `aps` wrapper.
/// `group` is written twice there, in `thread-id` and in a custom field, so it counts twice.
fn payload_size(bark_data: &Map<String, Value>) -> usize {
    let twice = match bark_data.get("group") {
        Some(group @ Value::String(_)) => encoded_size(group),
        _ => 0,
    };
    encoded_size(bark_data) + twice
}

/// The bytes of `text` as a JSON string, without the quotes.
fn string_size(text: &str) -> usize {
    encoded_size(text) - 2
}

/// `text`, cut so that it fits `limit` bytes inside a JSON string. A cut text ends with `…`.
/// If not one character fits, the result is empty.
///
/// The cut is between characters. `\n` and `"` take two bytes, and `<`, `>` and `&` take six.
pub fn fit_to_bytes(text: &str, limit: usize) -> String {
    if string_size(text) <= limit {
        return text.to_owned();
    }
    // `ends[n]` is the byte offset after the first n characters.
    let ends: Vec<usize> = text
        .char_indices()
        .map(|(offset, _)| offset)
        .chain([text.len()])
        .collect();
    let cut = |chars: usize| format!("{}{ELLIPSIS}", pycompat::rstrip(&text[..ends[chars]]));
    let (mut low, mut high) = (0, (ends.len() - 1).min(limit));
    while low < high {
        let mid = (low + high).div_ceil(2);
        if string_size(&cut(mid)) <= limit {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    if low > 0 { cut(low) } else { String::new() }
}

/// `str(value or "")`, for the values that a push body holds.
fn truthy_text(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null | Value::Bool(false)) => String::new(),
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(n)) if n.as_f64() == Some(0.0) => String::new(),
        Some(Value::Number(n)) => number_text(n),
        Some(Value::Bool(true)) => "True".into(),
        Some(other) => other.to_string(),
    }
}

/// The two steps after the event fields are in the body: `volume`, only at level `critical`,
/// then `markdown`, in the bytes that are left.
///
/// The order matters. Event metadata may set the level to `critical`, and the other fields must
/// be final before `markdown` can know how much room it has.
pub fn finish_payload(
    bark_data: &mut Map<String, Value>,
    config: &impl Settings,
    metadata: Option<&Map<String, Value>>,
) {
    if bark_data.get("level").and_then(Value::as_str) == Some("critical") {
        let volume = setting(config, "bark_volume");
        bark_data.insert("volume".into(), Value::from(as_text(&volume)));
    }
    if setting(config, "bark_markdown") != Value::Bool(true) {
        return;
    }
    let summary = truthy_text(bark_data.get("body"));
    let source = metadata
        .and_then(|data| data.get(BARK_FULL_MESSAGE_KEY))
        .and_then(Value::as_str)
        .filter(|text| !pycompat::strip(text).is_empty())
        .map_or_else(|| summary.clone(), str::to_owned);
    let used = payload_size(bark_data) + r#","markdown":"""#.len();
    // Markdown replaces the body in the alert. A markdown that cannot even hold the summary shows
    // less than none, so it is not sent.
    let needed = string_size(&summary).max(1);
    let Some(room) = BARK_PAYLOAD_BUDGET
        .checked_sub(used)
        .filter(|room| *room >= needed)
    else {
        return;
    };
    let markdown = fit_to_bytes(pycompat::strip(&source), room);
    if !markdown.is_empty() {
        bark_data.insert("markdown".into(), Value::from(markdown));
    }
}
