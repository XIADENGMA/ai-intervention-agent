//! `parse_options_header` of Werkzeug 3.1.9 and the percent decoding it relies on.
//!
//! A header such as `Content-Type: multipart/form-data; boundary=x` is a value and a list of
//! `key=value` parameters. Werkzeug parses it with the rules of RFC 9110 for parameters and of
//! RFC 2231 for continuations and charsets. The form reader needs it for the content type of the
//! request, for the `Content-Disposition` of each part and for the charset of a text part.

use std::collections::BTreeMap;
use std::fmt::Write as _;

/// The parameters of a header. Keys are lower case. A key that was given twice keeps its last
/// value, and a key given in continuations (`name*0`, `name*1`) holds the joined value.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Options(BTreeMap<String, String>);

impl Options {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The parameters in the order of their keys.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
    }
}

/// The charsets that a parameter or a text part may name. Anything else is left as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Charset {
    Ascii,
    Latin1,
    Utf8,
}

impl Charset {
    /// The names Werkzeug accepts, in lower case: `ascii`, `us-ascii`, `utf-8`, `iso-8859-1`.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "ascii" | "us-ascii" => Some(Self::Ascii),
            "utf-8" => Some(Self::Utf8),
            "iso-8859-1" => Some(Self::Latin1),
            _ => None,
        }
    }

    /// `bytes.decode(name, "replace")`.
    pub fn decode(self, bytes: &[u8]) -> String {
        match self {
            Self::Ascii => bytes
                .iter()
                .map(|&byte| {
                    if byte < 0x80 {
                        char::from(byte)
                    } else {
                        '\u{fffd}'
                    }
                })
                .collect(),
            Self::Latin1 => bytes.iter().map(|&byte| char::from(byte)).collect(),
            Self::Utf8 => decode_utf8(bytes, Invalid::Replace),
        }
    }
}

/// What a decoder does with a byte sequence that is not UTF-8.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Invalid {
    /// The `replace` handler: one U+FFFD for each invalid sequence.
    Replace,
    /// The `werkzeug.url_quote` handler: each invalid byte as `%XX`.
    Quote,
}

fn decode_utf8(bytes: &[u8], handler: Invalid) -> String {
    let mut out = String::with_capacity(bytes.len());
    for chunk in bytes.utf8_chunks() {
        out.push_str(chunk.valid());
        match handler {
            Invalid::Replace if !chunk.invalid().is_empty() => out.push('\u{fffd}'),
            Invalid::Replace => {}
            Invalid::Quote => {
                for byte in chunk.invalid() {
                    // Writing to a `String` cannot fail.
                    let _ = write!(out, "%{byte:02X}");
                }
            }
        }
    }
    out
}

/// A character of a token: `[\w!#$%&'*+\-.^`|~]` with `re.ASCII`.
fn is_token(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b'_' | b'!'
                | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'\''
                | b'*'
                | b'+'
                | b'-'
                | b'.'
                | b'^'
                | b'`'
                | b'|'
                | b'~'
        )
}

/// A token character that is not a quote: what `charset'language'` may hold.
fn is_charset_char(byte: u8) -> bool {
    byte != b'\'' && is_token(byte)
}

fn trim_blank(text: &str) -> &str {
    text.trim_matches([' ', '\t'])
}

/// `parse_options_header`: the value before the first `;` and the parameters after it. The value
/// keeps its case. `None` and a header with no parameters give no options. A part that is not a
/// valid parameter is skipped.
pub fn parse_options_header(value: Option<&str>) -> (String, Options) {
    let Some(value) = value else {
        return (String::new(), Options::default());
    };
    let (head, rest) = value.split_once(';').unwrap_or((value, ""));
    let head = trim_blank(head);
    let rest = trim_blank(rest);
    if head.is_empty() || rest.is_empty() {
        return (head.to_owned(), Options::default());
    }
    (head.to_owned(), build_options(collect_parts(rest)))
}

/// The `key=value` parts, with the value as written: a token, or a quoted string with its quotes.
fn collect_parts(rest: &str) -> Vec<(String, String)> {
    let bytes = rest.as_bytes();
    let mut parts = Vec::new();
    let mut scan = 0;
    while scan < bytes.len() {
        if let Some(key_end) = key_end_at(bytes, scan) {
            let key = rest[scan..key_end].to_ascii_lowercase();
            scan = key_end + 1;
            let token_end = scan + bytes[scan..].iter().take_while(|&&b| is_token(b)).count();
            if token_end > scan {
                parts.push((key, rest[scan..token_end].to_owned()));
            } else if bytes.get(scan) == Some(&b'"') {
                // Without a closing quote the rest of the header is dropped.
                let Some(after) = closing_quote(bytes, scan + 1) else {
                    break;
                };
                parts.push((key, rest[scan..after].to_owned()));
                scan = after;
            }
        }
        match delimiter_end(bytes, scan) {
            Some(end) => scan = end,
            None => break,
        }
    }
    parts
}

/// The position of the `=` that ends a key which starts at `at`.
fn key_end_at(bytes: &[u8], at: usize) -> Option<usize> {
    let run = bytes[at..].iter().take_while(|&&b| is_token(b)).count();
    (run > 0 && bytes.get(at + run) == Some(&b'=')).then_some(at + run)
}

/// The position after the quote that closes a string whose content starts at `from`. A backslash
/// escapes a backslash or a quote. Any other backslash is an ordinary character.
fn closing_quote(bytes: &[u8], from: usize) -> Option<usize> {
    let mut at = from;
    while at < bytes.len() {
        if bytes[at] == b'\\' && matches!(bytes.get(at + 1), Some(b'\\' | b'"')) {
            at += 2;
        } else if bytes[at] == b'"' {
            return Some(at + 1);
        } else {
            at += 1;
        }
    }
    None
}

/// The position after the next `;` at or after `from` and the blanks that follow it.
fn delimiter_end(bytes: &[u8], from: usize) -> Option<usize> {
    let tail = bytes.get(from..)?;
    let semicolon = from + tail.iter().position(|&b| b == b';')?;
    let blanks = bytes[semicolon + 1..]
        .iter()
        .take_while(|&&b| b == b' ' || b == b'\t')
        .count();
    Some(semicolon + 1 + blanks)
}

/// The marker at the end of a key: `*N` for a continuation, `*` for a charset, or both.
struct Mark {
    start: usize,
    continuation: bool,
    charset: bool,
}

/// `_parameter_mark_re.search(key)` with the empty match left out: the first position from which
/// the rest of the key is `(\*\d+)?\*?`.
fn search_mark(key: &str) -> Option<Mark> {
    let bytes = key.as_bytes();
    for start in 0..bytes.len() {
        if bytes[start] != b'*' {
            continue;
        }
        let digits = bytes[start + 1..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count();
        let after_digits = start + 1 + digits;
        if digits > 0 {
            if after_digits == bytes.len() {
                return Some(Mark {
                    start,
                    continuation: true,
                    charset: false,
                });
            }
            if bytes[after_digits] == b'*' && after_digits + 1 == bytes.len() {
                return Some(Mark {
                    start,
                    continuation: true,
                    charset: true,
                });
            }
        }
        if start + 1 == bytes.len() {
            return Some(Mark {
                start,
                continuation: false,
                charset: true,
            });
        }
    }
    None
}

/// `_charset_value_re`: `charset'language'value`, where the value is token characters. The charset
/// and the language may be empty.
fn split_charset_value(text: &str) -> Option<(&str, &str)> {
    let bytes = text.as_bytes();
    let charset_end = bytes.iter().take_while(|&&b| is_charset_char(b)).count();
    if bytes.get(charset_end) != Some(&b'\'') {
        return None;
    }
    let language_start = charset_end + 1;
    let language_end = language_start
        + bytes[language_start..]
            .iter()
            .take_while(|&&b| is_charset_char(b))
            .count();
    if bytes.get(language_end) != Some(&b'\'') {
        return None;
    }
    let value = &text[language_end + 1..];
    (!value.is_empty() && value.bytes().all(is_token)).then_some((&text[..charset_end], value))
}

/// `unquote_header_value`: without the quotes, and with each `\x` as `x`.
fn unquote_header_value(value: &str) -> String {
    if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') {
        return unslash(&value[1..value.len() - 1]);
    }
    value.to_owned()
}

/// `re.sub(r"\\(.)", r"\1", text)`: a backslash and the character after it become that character.
/// A backslash before a line feed, or at the end, stays.
fn unslash(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, chars.peek()) {
            ('\\', Some(&next)) if next != '\n' => {
                out.push(next);
                chars.next();
            }
            _ => out.push(c),
        }
    }
    out
}

fn build_options(parts: Vec<(String, String)>) -> Options {
    let mut options: BTreeMap<String, String> = BTreeMap::new();
    let mut continuations: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut continuation_encodings: BTreeMap<String, String> = BTreeMap::new();

    for (mut key, mut value) in parts {
        let mut encoding: Option<String> = None;
        let (mut has_continuation, mut has_charset) = (false, false);
        if let Some(mark) = search_mark(&key) {
            has_continuation = mark.continuation;
            has_charset = mark.charset;
            key.truncate(mark.start);
        }

        if has_charset {
            if let Some((charset, rest)) = split_charset_value(&value) {
                encoding = Some(charset.to_ascii_lowercase());
                value = rest.to_owned();
            }
            if encoding.as_deref().is_none_or(str::is_empty) && has_continuation {
                encoding = continuation_encodings.get(&key).cloned();
            }
            if let Some(charset) = encoding.as_deref().and_then(Charset::from_name) {
                value = unquote(&value, charset);
            }
        } else {
            value = unquote_header_value(&value).replace("%22", "\"");
        }

        if has_continuation {
            options.remove(&key);
            if let Some(encoding) = encoding.filter(|name| !name.is_empty()) {
                continuation_encodings.insert(key.clone(), encoding);
            }
            continuations.entry(key).or_default().push(value);
        } else {
            if continuations.remove(&key).is_some() {
                continuation_encodings.remove(&key);
            }
            options.insert(key, value);
        }
    }
    for (key, pieces) in continuations {
        options.insert(key, pieces.concat());
    }
    Options(options)
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// `unquote_to_bytes`: each `%XX` with two hex digits becomes a byte, any other `%` stays.
fn unquote_to_bytes(text: &[u8]) -> Vec<u8> {
    let mut pieces = text.split(|&byte| byte == b'%');
    let mut out = Vec::with_capacity(text.len());
    if let Some(first) = pieces.next() {
        out.extend_from_slice(first);
    }
    for item in pieces {
        match (
            item.first().copied().and_then(hex_value),
            item.get(1).copied().and_then(hex_value),
        ) {
            (Some(high), Some(low)) => {
                out.push(high << 4 | low);
                out.extend_from_slice(&item[2..]);
            }
            _ => {
                out.push(b'%');
                out.extend_from_slice(item);
            }
        }
    }
    out
}

fn unquote_with(text: &str, decode: impl Fn(&[u8]) -> String) -> String {
    if !text.contains('%') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(next) = rest.chars().next() {
        let run = rest.bytes().take_while(u8::is_ascii).count();
        if run > 0 {
            out.push_str(&decode(&unquote_to_bytes(&rest.as_bytes()[..run])));
            rest = &rest[run..];
        } else {
            out.push(next);
            rest = &rest[next.len_utf8()..];
        }
    }
    out
}

/// `urllib.parse.unquote(text, encoding)` with the `replace` handler. Each run of ASCII
/// characters is decoded on its own and the other characters pass through.
fn unquote(text: &str, charset: Charset) -> String {
    unquote_with(text, |bytes| charset.decode(bytes))
}

/// `urllib.parse.unquote_plus(text, "utf-8", "werkzeug.url_quote")`: a plus is a space, and a byte
/// that is not UTF-8 stays as `%XX`.
fn unquote_plus_quoting(text: &str) -> String {
    unquote_with(&text.replace('+', " "), |bytes| {
        decode_utf8(bytes, Invalid::Quote)
    })
}

/// `urllib.parse.parse_qsl(text, keep_blank_values=True, errors="werkzeug.url_quote")`: the
/// fields of a `application/x-www-form-urlencoded` body, in order. Only `&` separates fields.
pub fn parse_qsl(text: &str) -> Vec<(String, String)> {
    text.split('&')
        .filter(|field| !field.is_empty())
        .map(|field| {
            let (name, value) = field.split_once('=').unwrap_or((field, ""));
            (unquote_plus_quoting(name), unquote_plus_quoting(value))
        })
        .collect()
}
