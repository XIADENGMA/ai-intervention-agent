//! The options of a Bark push: alert level, volume, sound, group, history and the rest.
//!
//! The old page reads every option with one function, whether the value comes from a box, from the
//! server or from the copy kept in the browser. The rules are those of `bark_options.py`: a box
//! shows what the server keeps, and a value that the server would refuse never leaves the page,
//! because one refused value is a 400 for the whole save. A reader gives `None` for a value that the
//! server would refuse and the value that the server keeps for any other.
//!
//! The white space of these readers is the set of Python's `split()` and `strip()`, not that of
//! JavaScript: it has U+001C to U+001F and U+0085, and it lacks U+FEFF.

use serde_json::{Map, Value};

use crate::jscompat::{self, JsValue};

pub const LEVELS: [&str; 5] = ["default", "active", "timeSensitive", "passive", "critical"];
pub const ARCHIVE_MODES: [&str; 3] = ["default", "always", "never"];
pub const VOLUME_MIN: i64 = 0;
pub const VOLUME_MAX: i64 = 10;
pub const VOLUME_DEFAULT: i64 = 5;
pub const TTL_MAX: i64 = 31_536_000;
pub const LINE_MAX: usize = 100;
pub const IMAGE_MAX: usize = 2048;
const TRUE_WORDS: [&str; 5] = ["1", "true", "yes", "y", "on"];
const FALSE_WORDS: [&str; 5] = ["0", "false", "no", "n", "off"];

/// The white space of Python's `str.split()` and `str.strip()`.
fn is_space(c: char) -> bool {
    matches!(
        c,
        '\u{9}'..='\u{d}'
            | '\u{1c}'..='\u{20}'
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

/// The category Cc: U+0000 to U+001F and U+007F to U+009F.
fn is_control(c: char) -> bool {
    c <= '\u{1f}' || ('\u{7f}'..='\u{9f}').contains(&c)
}

/// A value of an option once read: the three kinds that the page keeps.
#[derive(Debug, Clone, PartialEq)]
pub enum BarkValue {
    Text(String),
    Number(i64),
    Flag(bool),
}

impl BarkValue {
    /// `String(value)`: what a box shows for the value.
    pub fn display(&self) -> String {
        match self {
            BarkValue::Text(text) => text.clone(),
            BarkValue::Number(number) => number.to_string(),
            BarkValue::Flag(flag) => flag.to_string(),
        }
    }

    fn to_js(&self) -> JsValue {
        match self {
            BarkValue::Text(text) => JsValue::String(text.clone()),
            BarkValue::Number(number) => JsValue::Number(*number as f64),
            BarkValue::Flag(flag) => JsValue::Bool(*flag),
        }
    }

    /// The value as JSON: a text, a whole number or a flag.
    pub fn to_json(&self) -> Value {
        match self {
            BarkValue::Text(text) => Value::String(text.clone()),
            BarkValue::Number(number) => Value::from(*number),
            BarkValue::Flag(flag) => Value::Bool(*flag),
        }
    }
}

/// `_barkText`: a string as it is, a finite number as its text, anything else as nothing.
fn text_of(value: &JsValue) -> String {
    match value {
        JsValue::String(text) => text.clone(),
        JsValue::Number(number) if number.is_finite() => jscompat::number_to_string(*number),
        _ => String::new(),
    }
}

/// `_barkStrip`: the white space at both ends goes.
pub(super) fn strip(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// The text that the number pattern `^[+-]?(\d+\.?\d*|\.\d+)(e[+-]?\d+)?$` (case blind) accepts.
fn is_number_text(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut at = 0;
    let digits = |at: &mut usize| {
        let start = *at;
        while *at < bytes.len() && bytes[*at].is_ascii_digit() {
            *at += 1;
        }
        *at - start
    };
    if at < bytes.len() && (bytes[at] == b'+' || bytes[at] == b'-') {
        at += 1;
    }
    if digits(&mut at) > 0 {
        if at < bytes.len() && bytes[at] == b'.' {
            at += 1;
            digits(&mut at);
        }
    } else if at < bytes.len() && bytes[at] == b'.' {
        at += 1;
        if digits(&mut at) == 0 {
            return false;
        }
    } else {
        return false;
    }
    if at < bytes.len() && (bytes[at] == b'e' || bytes[at] == b'E') {
        at += 1;
        if at < bytes.len() && (bytes[at] == b'+' || bytes[at] == b'-') {
            at += 1;
        }
        if digits(&mut at) == 0 {
            return false;
        }
    }
    at == bytes.len()
}

/// `_barkNumber`: the value as a finite number, or `None`.
fn number_of(value: &JsValue) -> Option<f64> {
    let text = text_of(value);
    let text = strip(&text);
    if !is_number_text(text) {
        return None;
    }
    let number = jscompat::string_to_number(text);
    number.is_finite().then_some(number)
}

/// `_barkChoice`: an empty value is the first choice, and a choice is matched without regard to
/// case. The choice is given back in its own spelling.
fn choice(value: &JsValue, choices: &[&'static str]) -> Option<BarkValue> {
    let folded = jscompat::to_lower_case(strip(&text_of(value)));
    if folded.is_empty() {
        return choices.first().map(|c| BarkValue::Text((*c).to_owned()));
    }
    choices
        .iter()
        .find(|choice| jscompat::to_lower_case(choice) == folded)
        .map(|choice| BarkValue::Text((*choice).to_owned()))
}

/// `_barkArchive`: the three modes, and the words of a hand-written file for always and never.
fn archive(value: &JsValue) -> Option<BarkValue> {
    let word = |text: &str| Some(BarkValue::Text(text.to_owned()));
    if let JsValue::Bool(flag) = value {
        return word(if *flag { "always" } else { "never" });
    }
    let folded = jscompat::to_lower_case(strip(&text_of(value)));
    if folded.is_empty() {
        return word(ARCHIVE_MODES[0]);
    }
    if ARCHIVE_MODES.contains(&folded.as_str()) {
        return word(&folded);
    }
    if TRUE_WORDS.contains(&folded.as_str()) {
        return word("always");
    }
    if FALSE_WORDS.contains(&folded.as_str()) {
        return word("never");
    }
    None
}

/// `_barkFlag`: a boolean as it is, a number unless it is zero or NaN, anything else when its text
/// is one of the true words.
fn flag(value: &JsValue) -> BarkValue {
    BarkValue::Flag(match value {
        JsValue::Bool(flag) => *flag,
        JsValue::Number(number) => *number != 0.0 && !number.is_nan(),
        other => {
            let folded = jscompat::to_lower_case(strip(&text_of(other)));
            TRUE_WORDS.contains(&folded.as_str())
        }
    })
}

/// `_barkVolume`: the integer part, kept between 0 and 10. No number is 5.
fn volume(value: &JsValue) -> BarkValue {
    match number_of(value) {
        None => BarkValue::Number(VOLUME_DEFAULT),
        Some(number) => {
            BarkValue::Number(number.trunc().clamp(VOLUME_MIN as f64, VOLUME_MAX as f64) as i64)
        }
    }
}

/// `_barkTtl`: seconds, 0 for none, one year at most.
fn ttl(value: &JsValue) -> BarkValue {
    match number_of(value) {
        Some(number) if number > 0.0 => {
            BarkValue::Number(number.trunc().min(TTL_MAX as f64) as i64)
        }
        _ => BarkValue::Number(0),
    }
}

/// `_barkLine`: one line. Runs of white space become one space, control characters go, the length
/// is cut to 100 code points, and the space that the cut leaves at the end goes.
fn line(value: &JsValue) -> BarkValue {
    let text = text_of(value);
    let folded = text
        .split(is_space)
        .filter(|piece| !piece.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let cut: String = folded
        .chars()
        .filter(|c| !is_control(*c))
        .take(LINE_MAX)
        .collect();
    BarkValue::Text(cut.trim_end_matches(is_space).to_owned())
}

/// `_barkSound`: empty, or a file name of 64 characters at most that starts with a letter or digit.
fn sound(value: &JsValue) -> Option<BarkValue> {
    let text = text_of(value);
    let text = strip(&text);
    if text.is_empty() {
        return Some(BarkValue::Text(String::new()));
    }
    let bytes = text.as_bytes();
    let fits = (1..=64).contains(&bytes.len())
        && bytes[0].is_ascii_alphanumeric()
        && bytes[1..]
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
    fits.then(|| BarkValue::Text(text.to_owned()))
}

/// The start of the image pattern `^https?://` with the flags `i` and `u`. In that mode the
/// long s (U+017F) folds to `s`, so `httpſ://` is accepted, as it is on the page.
fn after_scheme(text: &str) -> Option<&str> {
    let mut chars = text.char_indices();
    for expected in ['h', 't', 't', 'p'] {
        let (_, c) = chars.next()?;
        if c.to_ascii_lowercase() != expected {
            return None;
        }
    }
    let mut rest = chars.as_str();
    if let Some(c) = rest.chars().next()
        && matches!(c, 's' | 'S' | '\u{17f}')
    {
        rest = &rest[c.len_utf8()..];
    }
    rest.strip_prefix("://")
}

/// `_barkImage`: empty, or an http or https address of 2048 code points at most with no white
/// space in it.
fn image(value: &JsValue) -> Option<BarkValue> {
    let text = text_of(value);
    let text = strip(&text);
    if text.is_empty() {
        return Some(BarkValue::Text(String::new()));
    }
    let fits = text.chars().count() <= IMAGE_MAX;
    let rest = after_scheme(text)?;
    (fits && !rest.is_empty() && !rest.chars().any(is_space))
        .then(|| BarkValue::Text(text.to_owned()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reader {
    Level,
    Volume,
    Sound,
    Flag,
    Line,
    Archive,
    Ttl,
    Image,
}

/// The place of an option in [`BarkOptions`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Level,
    Volume,
    Sound,
    Call,
    Group,
    IsArchive,
    Ttl,
    Subtitle,
    Image,
    Markdown,
    Retract,
}

/// One row of `BARK_OPTIONS`.
#[derive(Debug, Clone, Copy)]
pub struct BarkOption {
    pub field: Field,
    /// The name that the page keeps the value under and sends to `/api/update-notification-config`.
    pub key: &'static str,
    /// The name in the configuration file, in `/api/get-notification-config` and in
    /// `/api/test-bark`.
    pub server: &'static str,
    /// The id of the box.
    pub id: &'static str,
    /// The box is a check box.
    pub flag: bool,
    /// Whether the test push carries the value.
    pub send_on_test: bool,
    /// The key of the message for a value that was refused, for the two boxes with a strict format.
    pub invalid: Option<&'static str>,
    reader: Reader,
}

impl BarkOption {
    /// The value that the server keeps for `value`, or `None` when the server would refuse it.
    pub fn read(&self, value: &JsValue) -> Option<BarkValue> {
        match self.reader {
            Reader::Level => choice(value, &LEVELS),
            Reader::Volume => Some(volume(value)),
            Reader::Sound => sound(value),
            Reader::Flag => Some(flag(value)),
            Reader::Line => Some(line(value)),
            Reader::Archive => archive(value),
            Reader::Ttl => Some(ttl(value)),
            Reader::Image => image(value),
        }
    }
}

const fn option(
    field: Field,
    key: &'static str,
    server: &'static str,
    id: &'static str,
    reader: Reader,
) -> BarkOption {
    BarkOption {
        field,
        key,
        server,
        id,
        flag: false,
        send_on_test: true,
        invalid: None,
        reader,
    }
}

/// The options in the order of the page.
pub const BARK_OPTIONS: [BarkOption; 11] = [
    option(
        Field::Level,
        "barkLevel",
        "bark_level",
        "bark-level",
        Reader::Level,
    ),
    option(
        Field::Volume,
        "barkVolume",
        "bark_volume",
        "bark-volume",
        Reader::Volume,
    ),
    BarkOption {
        invalid: Some("status.barkSoundInvalid"),
        ..option(
            Field::Sound,
            "barkSound",
            "bark_sound",
            "bark-sound",
            Reader::Sound,
        )
    },
    BarkOption {
        flag: true,
        ..option(
            Field::Call,
            "barkCall",
            "bark_call",
            "bark-call",
            Reader::Flag,
        )
    },
    option(
        Field::Group,
        "barkGroup",
        "bark_group",
        "bark-group",
        Reader::Line,
    ),
    option(
        Field::IsArchive,
        "barkIsArchive",
        "bark_is_archive",
        "bark-is-archive",
        Reader::Archive,
    ),
    option(Field::Ttl, "barkTtl", "bark_ttl", "bark-ttl", Reader::Ttl),
    option(
        Field::Subtitle,
        "barkSubtitle",
        "bark_subtitle",
        "bark-subtitle",
        Reader::Line,
    ),
    BarkOption {
        invalid: Some("status.barkImageInvalid"),
        ..option(
            Field::Image,
            "barkImage",
            "bark_image",
            "bark-image",
            Reader::Image,
        )
    },
    BarkOption {
        flag: true,
        ..option(
            Field::Markdown,
            "barkMarkdown",
            "bark_markdown",
            "bark-markdown",
            Reader::Flag,
        )
    },
    // Not a parameter of the push: it decides whether the push of a task is taken back when the
    // task ends. The test push belongs to no task, so it does not carry it.
    BarkOption {
        flag: true,
        send_on_test: false,
        ..option(
            Field::Retract,
            "barkRetract",
            "bark_retract",
            "bark-retract",
            Reader::Flag,
        )
    },
];

/// `BARK_OPTION_BY_ID.get(id)`.
pub fn option_by_id(id: &str) -> Option<&'static BarkOption> {
    BARK_OPTIONS.iter().find(|option| option.id == id)
}

/// Which spelling a source of values uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spelling {
    /// The page (`barkLevel`).
    Page,
    /// The server (`bark_level`).
    Server,
}

/// The options as the page holds them. Every value has been through its reader.
#[derive(Debug, Clone, PartialEq)]
pub struct BarkOptions {
    pub level: String,
    pub volume: i64,
    pub sound: String,
    pub call: bool,
    pub group: String,
    pub is_archive: String,
    pub ttl: i64,
    pub subtitle: String,
    pub image: String,
    pub markdown: bool,
    pub retract: bool,
}

impl Default for BarkOptions {
    fn default() -> Self {
        BarkOptions {
            level: "default".to_owned(),
            volume: VOLUME_DEFAULT,
            sound: String::new(),
            call: false,
            group: String::new(),
            is_archive: "default".to_owned(),
            ttl: 0,
            subtitle: String::new(),
            image: String::new(),
            markdown: false,
            retract: false,
        }
    }
}

impl BarkOptions {
    /// The value of a field, as a [`BarkValue`].
    pub fn get(&self, field: Field) -> BarkValue {
        match field {
            Field::Level => BarkValue::Text(self.level.clone()),
            Field::Volume => BarkValue::Number(self.volume),
            Field::Sound => BarkValue::Text(self.sound.clone()),
            Field::Call => BarkValue::Flag(self.call),
            Field::Group => BarkValue::Text(self.group.clone()),
            Field::IsArchive => BarkValue::Text(self.is_archive.clone()),
            Field::Ttl => BarkValue::Number(self.ttl),
            Field::Subtitle => BarkValue::Text(self.subtitle.clone()),
            Field::Image => BarkValue::Text(self.image.clone()),
            Field::Markdown => BarkValue::Flag(self.markdown),
            Field::Retract => BarkValue::Flag(self.retract),
        }
    }

    /// Store a value that came from the reader of `field`. A value of another kind is ignored,
    /// which a reader never gives.
    pub fn set(&mut self, field: Field, value: BarkValue) {
        match (field, value) {
            (Field::Level, BarkValue::Text(text)) => self.level = text,
            (Field::Volume, BarkValue::Number(number)) => self.volume = number,
            (Field::Sound, BarkValue::Text(text)) => self.sound = text,
            (Field::Call, BarkValue::Flag(flag)) => self.call = flag,
            (Field::Group, BarkValue::Text(text)) => self.group = text,
            (Field::IsArchive, BarkValue::Text(text)) => self.is_archive = text,
            (Field::Ttl, BarkValue::Number(number)) => self.ttl = number,
            (Field::Subtitle, BarkValue::Text(text)) => self.subtitle = text,
            (Field::Image, BarkValue::Text(text)) => self.image = text,
            (Field::Markdown, BarkValue::Flag(flag)) => self.markdown = flag,
            (Field::Retract, BarkValue::Flag(flag)) => self.retract = flag,
            _ => {}
        }
    }

    /// `_barkOptionsFrom`: every option read from `get`, which gives the value of a name.
    /// A value that is missing or refused is the default.
    pub fn from_source(get: impl Fn(&str) -> JsValue, spelling: Spelling) -> BarkOptions {
        let mut options = BarkOptions::default();
        for option in &BARK_OPTIONS {
            let name = match spelling {
                Spelling::Page => option.key,
                Spelling::Server => option.server,
            };
            if let Some(value) = option.read(&get(name)) {
                options.set(option.field, value);
            }
        }
        options
    }

    /// `_barkOptionsFrom` for a JSON value. Anything but an object has no property, so every
    /// option is the default.
    pub fn from_json(source: &Value, spelling: Spelling) -> BarkOptions {
        match source {
            Value::Object(map) => BarkOptions::from_source(
                |name| map.get(name).map_or(JsValue::Undefined, JsValue::from),
                spelling,
            ),
            _ => BarkOptions::default(),
        }
    }

    /// The options read again by their readers. A value that came from a reader does not change.
    pub fn normalized(&self) -> BarkOptions {
        let mut options = BarkOptions::default();
        for option in &BARK_OPTIONS {
            if let Some(value) = option.read(&self.get(option.field).to_js()) {
                options.set(option.field, value);
            }
        }
        options
    }

    /// The options under the names of the page, in the order of the table.
    pub fn write_json(&self, map: &mut Map<String, Value>) {
        for option in &BARK_OPTIONS {
            map.insert(option.key.to_owned(), self.get(option.field).to_json());
        }
    }

    /// `_barkOptionsForTest`: the options that a test push carries, under the names of
    /// `/api/test-bark`.
    pub fn for_test_json(&self) -> Map<String, Value> {
        let kept = self.normalized();
        let mut map = Map::new();
        for option in &BARK_OPTIONS {
            if option.send_on_test {
                map.insert(option.server.to_owned(), kept.get(option.field).to_json());
            }
        }
        map
    }
}
