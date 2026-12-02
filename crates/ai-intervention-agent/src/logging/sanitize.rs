//! Redaction of secrets and escaping of control characters in log text.
//!
//! The 14 patterns of `LogSanitizer` are Python `re` patterns. Python and Rust disagree on two
//! things that they use. Python's `\w` is `str.isalnum()` or `_`: every letter and number, no
//! combining marks, and no connector punctuation but `_`. Python's `\s` is `str.isspace()`, which
//! includes U+001C to U+001F. The `regex` crate differs on both, so each pattern is a small
//! matcher that follows the order in which Python's engine tries its alternatives. The recorded
//! vectors check every one of them.

use std::borrow::Cow;

use unicode_general_category::{GeneralCategory, get_general_category};

use crate::pycompat::is_space;

/// What replaces a secret.
pub const REDACTED: &str = "***REDACTED***";

/// A message with none of these substrings cannot match a pattern, so the patterns are skipped.
const SENSITIVE_LOG_MARKERS: &[&str] = &[
    "password",
    "passwd",
    "secret",
    "private",
    "sk-",
    "xox",
    "ghp_",
    "ghs_",
    "gho_",
    "ghu_",
    "ghr_",
    "github_pat_",
    "AKIA",
    "AIza",
    "hf_",
    "sk_live_",
    "sk_test_",
    "pk_live_",
    "pk_test_",
    "http://",
    "https://",
    "eyJ",
];

/// Replaces passwords, API keys, tokens and URL credentials with [`REDACTED`].
#[derive(Debug, Default, Clone, Copy)]
pub struct LogSanitizer;

impl LogSanitizer {
    pub fn new() -> Self {
        Self
    }

    /// The message with every secret replaced. The patterns run one after the other, and each
    /// sees the output of the one before it.
    pub fn sanitize<'a>(&self, message: &'a str) -> Cow<'a, str> {
        if !SENSITIVE_LOG_MARKERS
            .iter()
            .any(|marker| message.contains(marker))
        {
            return Cow::Borrowed(message);
        }
        let mut current = Cow::Borrowed(message);
        for pattern in &PATTERNS {
            if let Some(replaced) = substitute(&current, pattern) {
                current = Cow::Owned(replaced);
            }
        }
        current
    }
}

/// The text of one log line: secrets redacted first, then NUL, line feed and carriage return
/// written as `\x00`, `\n` and `\r`.
///
/// The order matters. After the escape a line break is the two characters `\n`, and the letter
/// in front of `sk-` would take away the word boundary that the key pattern needs.
pub fn sanitize_log_text(text: &str) -> Cow<'_, str> {
    let sanitized = LogSanitizer.sanitize(text);
    if !sanitized.contains(['\0', '\n', '\r']) {
        return sanitized;
    }
    let mut escaped = String::with_capacity(sanitized.len() + 8);
    for c in sanitized.chars() {
        match c {
            '\0' => escaped.push_str("\\x00"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            other => escaped.push(other),
        }
    }
    Cow::Owned(escaped)
}

/// A match found at `start`. `keep_until` is the end of the part of the match that stays as
/// written. Only the URL pattern keeps something, the scheme and the user name.
struct Hit {
    keep_until: usize,
    end: usize,
    replacement: &'static str,
}

impl Hit {
    fn redact(start: usize, end: usize) -> Self {
        Self {
            keep_until: start,
            end,
            replacement: REDACTED,
        }
    }
}

struct Pattern {
    /// The bytes a match can begin with. Other positions are not tried.
    first: &'static [u8],
    matcher: fn(&str, usize) -> Option<Hit>,
}

const PATTERNS: [Pattern; 14] = [
    Pattern {
        first: b"p",
        matcher: password,
    },
    Pattern {
        first: b"p",
        matcher: passwd,
    },
    Pattern {
        first: b"s",
        matcher: secret_key,
    },
    Pattern {
        first: b"p",
        matcher: private_key,
    },
    Pattern {
        first: b"s",
        matcher: openai_key,
    },
    Pattern {
        first: b"x",
        matcher: slack_token,
    },
    Pattern {
        first: b"g",
        matcher: github_token,
    },
    Pattern {
        first: b"g",
        matcher: github_fine_grained_token,
    },
    Pattern {
        first: b"A",
        matcher: aws_access_key_id,
    },
    Pattern {
        first: b"A",
        matcher: google_api_key,
    },
    Pattern {
        first: b"h",
        matcher: hugging_face_token,
    },
    Pattern {
        first: b"sp",
        matcher: stripe_key,
    },
    Pattern {
        first: b"h",
        matcher: url_credentials,
    },
    Pattern {
        first: b"e",
        matcher: jwt,
    },
];

/// `re.sub` for one pattern: matches from left to right that do not overlap. `None` when
/// nothing matched.
fn substitute(text: &str, pattern: &Pattern) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out: Option<String> = None;
    let mut copied = 0;
    let mut pos = 0;
    while pos < bytes.len() {
        if pattern.first.contains(&bytes[pos])
            && let Some(hit) = (pattern.matcher)(text, pos)
        {
            let out = out.get_or_insert_with(|| String::with_capacity(text.len()));
            out.push_str(&text[copied..hit.keep_until]);
            out.push_str(hit.replacement);
            copied = hit.end;
            pos = hit.end;
        } else {
            pos += 1;
        }
    }
    out.map(|mut done| {
        done.push_str(&text[copied..]);
        done
    })
}

/// Python's `\w` for `str`: `isalnum()` or `_`.
fn is_word(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphanumeric() || c == '_';
    }
    matches!(
        get_general_category(c),
        GeneralCategory::UppercaseLetter
            | GeneralCategory::LowercaseLetter
            | GeneralCategory::TitlecaseLetter
            | GeneralCategory::ModifierLetter
            | GeneralCategory::OtherLetter
            | GeneralCategory::DecimalNumber
            | GeneralCategory::LetterNumber
            | GeneralCategory::OtherNumber
    )
}

/// Python's `\b`. It is false in an empty string. `index` must lie on a character boundary.
fn boundary(text: &str, index: usize) -> bool {
    if text.is_empty() {
        return false;
    }
    let before = text[..index].chars().next_back().is_some_and(is_word);
    let after = text[index..].chars().next().is_some_and(is_word);
    before != after
}

fn is_quote(bytes: &[u8], index: usize) -> bool {
    matches!(bytes.get(index), Some(b'"' | b'\''))
}

/// `\s*` from `pos`: the position after the white space.
fn skip_spaces(text: &str, pos: usize) -> usize {
    let rest = &text[pos..];
    let spaces = rest.len() - rest.trim_start_matches(is_space).len();
    pos + spaces
}

/// The length of the run of bytes in `class` that starts at `from`. A byte of a multi-byte
/// character is never in a class, so the run stops in front of it.
fn run_len(bytes: &[u8], from: usize, class: fn(u8) -> bool) -> usize {
    bytes[from..].iter().take_while(|b| class(**b)).count()
}

/// The end of a run of at least `min` characters for which `wanted` is true, or `None`.
fn char_run_end(text: &str, from: usize, min: usize, wanted: fn(char) -> bool) -> Option<usize> {
    let mut count = 0;
    let mut end = from;
    for (offset, c) in text[from..].char_indices() {
        if !wanted(c) {
            break;
        }
        count += 1;
        end = from + offset + c.len_utf8();
    }
    (count >= min).then_some(end)
}

fn class_alnum_underscore_dash(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
}

fn class_alnum_dash(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-'
}

fn class_alnum(b: u8) -> bool {
    b.is_ascii_alphanumeric()
}

fn class_alnum_underscore(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn class_upper_digit(b: u8) -> bool {
    b.is_ascii_uppercase() || b.is_ascii_digit()
}

fn class_secret_value(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'.' || b == b'_' || b == b'-'
}

fn not_space_or_quote(c: char) -> bool {
    !is_space(c) && c != '"' && c != '\''
}

/// What may follow `password` or `secret_key`: `["']?\s*[:=]\s*["']?`, the value, `["']?`.
///
/// Each step has one way to succeed. A quote that is not taken cannot start the value or the
/// separator, and white space that is given back cannot start the value, so Python's
/// backtracking finds nothing that this straight run misses.
fn assignment_tail(
    text: &str,
    from: usize,
    value: fn(&str, usize) -> Option<usize>,
) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut pos = from;
    if is_quote(bytes, pos) {
        pos += 1;
    }
    pos = skip_spaces(text, pos);
    if !matches!(bytes.get(pos), Some(b':' | b'=')) {
        return None;
    }
    pos = skip_spaces(text, pos + 1);
    if is_quote(bytes, pos) {
        pos += 1;
    }
    let end = value(text, pos)?;
    Some(if is_quote(bytes, end) { end + 1 } else { end })
}

/// `[^\s"']{6,}`
fn password_value(text: &str, pos: usize) -> Option<usize> {
    char_run_end(text, pos, 6, not_space_or_quote)
}

/// `[A-Za-z0-9._-]{16,}`
fn key_value(text: &str, pos: usize) -> Option<usize> {
    let len = run_len(text.as_bytes(), pos, class_secret_value);
    (len >= 16).then_some(pos + len)
}

fn password_like(text: &str, start: usize, word: &[u8]) -> Option<Hit> {
    if !text.as_bytes()[start..].starts_with(word) {
        return None;
    }
    assignment_tail(text, start + word.len(), password_value).map(|end| Hit::redact(start, end))
}

/// The position after `word`, an optional `_` or `-`, and `key`.
fn after_key_name(bytes: &[u8], start: usize, word: &[u8]) -> Option<usize> {
    if !bytes[start..].starts_with(word) {
        return None;
    }
    let mut pos = start + word.len();
    if matches!(bytes.get(pos), Some(b'_' | b'-')) {
        pos += 1;
    }
    bytes[pos..].starts_with(b"key").then_some(pos + 3)
}

fn key_like(text: &str, start: usize, word: &[u8]) -> Option<Hit> {
    let after = after_key_name(text.as_bytes(), start, word)?;
    assignment_tail(text, after, key_value).map(|end| Hit::redact(start, end))
}

/// `password["']?\s*[:=]\s*["']?[^\s"']{6,}["']?`
fn password(text: &str, start: usize) -> Option<Hit> {
    password_like(text, start, b"password")
}

/// `passwd["']?\s*[:=]\s*["']?[^\s"']{6,}["']?`
fn passwd(text: &str, start: usize) -> Option<Hit> {
    password_like(text, start, b"passwd")
}

/// `secret[_-]?key["']?\s*[:=]\s*["']?[A-Za-z0-9._-]{16,}["']?`
fn secret_key(text: &str, start: usize) -> Option<Hit> {
    key_like(text, start, b"secret")
}

/// `private[_-]?key["']?\s*[:=]\s*["']?[A-Za-z0-9._-]{16,}["']?`
fn private_key(text: &str, start: usize) -> Option<Hit> {
    key_like(text, start, b"private")
}

/// A token that starts at a word boundary: the prefix is checked by the caller, then a run of
/// `class` characters of at least `min`, then a word boundary. Python's engine takes the longest
/// run first and gives characters back until the boundary holds.
fn bounded_run(
    text: &str,
    start: usize,
    prefix_len: usize,
    class: fn(u8) -> bool,
    min: usize,
    exact: bool,
) -> Option<Hit> {
    if !boundary(text, start) {
        return None;
    }
    let run_start = start + prefix_len;
    let longest = run_len(text.as_bytes(), run_start, class);
    if longest < min {
        return None;
    }
    let end = if exact {
        Some(run_start + min).filter(|end| boundary(text, *end))
    } else {
        (min..=longest)
            .rev()
            .map(|len| run_start + len)
            .find(|end| boundary(text, *end))
    };
    end.map(|end| Hit::redact(start, end))
}

fn starts_with_at(text: &str, start: usize, prefix: &[u8]) -> bool {
    text.as_bytes()[start..].starts_with(prefix)
}

/// `\bsk-[A-Za-z0-9_-]{24,}\b`
fn openai_key(text: &str, start: usize) -> Option<Hit> {
    if !starts_with_at(text, start, b"sk-") {
        return None;
    }
    bounded_run(text, start, 3, class_alnum_underscore_dash, 24, false)
}

/// `\bxox[bpasr]-[A-Za-z0-9-]{20,}\b`
fn slack_token(text: &str, start: usize) -> Option<Hit> {
    let bytes = text.as_bytes();
    if !bytes[start..].starts_with(b"xox")
        || !matches!(bytes.get(start + 3), Some(b'b' | b'p' | b'a' | b's' | b'r'))
        || bytes.get(start + 4) != Some(&b'-')
    {
        return None;
    }
    bounded_run(text, start, 5, class_alnum_dash, 20, false)
}

/// `\bgh[psour]_[A-Za-z0-9]{36}\b`
fn github_token(text: &str, start: usize) -> Option<Hit> {
    let bytes = text.as_bytes();
    if !bytes[start..].starts_with(b"gh")
        || !matches!(bytes.get(start + 2), Some(b'p' | b's' | b'o' | b'u' | b'r'))
        || bytes.get(start + 3) != Some(&b'_')
    {
        return None;
    }
    bounded_run(text, start, 4, class_alnum, 36, true)
}

/// `\bgithub_pat_[A-Za-z0-9_]{60,}\b`
fn github_fine_grained_token(text: &str, start: usize) -> Option<Hit> {
    if !starts_with_at(text, start, b"github_pat_") {
        return None;
    }
    bounded_run(text, start, 11, class_alnum_underscore, 60, false)
}

/// `\bAKIA[A-Z0-9]{16}\b`
fn aws_access_key_id(text: &str, start: usize) -> Option<Hit> {
    if !starts_with_at(text, start, b"AKIA") {
        return None;
    }
    bounded_run(text, start, 4, class_upper_digit, 16, true)
}

/// `\bAIza[0-9A-Za-z_-]{35}\b`
fn google_api_key(text: &str, start: usize) -> Option<Hit> {
    if !starts_with_at(text, start, b"AIza") {
        return None;
    }
    bounded_run(text, start, 4, class_alnum_underscore_dash, 35, true)
}

/// `\bhf_[A-Za-z0-9]{34,}\b`
fn hugging_face_token(text: &str, start: usize) -> Option<Hit> {
    if !starts_with_at(text, start, b"hf_") {
        return None;
    }
    bounded_run(text, start, 3, class_alnum, 34, false)
}

/// `\b(?:sk|pk)_(?:live|test)_[0-9A-Za-z]{16,}\b`
fn stripe_key(text: &str, start: usize) -> Option<Hit> {
    const PREFIXES: [&[u8]; 4] = [b"sk_live_", b"sk_test_", b"pk_live_", b"pk_test_"];
    let rest = &text.as_bytes()[start..];
    let prefix = PREFIXES.iter().find(|prefix| rest.starts_with(prefix))?;
    bounded_run(text, start, prefix.len(), class_alnum, 16, false)
}

/// `(https?://)([^:/\s]+):([^@/\s]+)@`, replaced by the scheme, the user name, `:***REDACTED***@`.
fn url_credentials(text: &str, start: usize) -> Option<Hit> {
    let bytes = text.as_bytes();
    if !bytes[start..].starts_with(b"http") {
        return None;
    }
    let mut pos = start + 4;
    if bytes.get(pos) == Some(&b's') {
        pos += 1;
    }
    if !bytes[pos..].starts_with(b"://") {
        return None;
    }
    pos += 3;
    let user_end = char_run_end(text, pos, 1, |c| c != ':' && c != '/' && !is_space(c))?;
    if bytes.get(user_end) != Some(&b':') {
        return None;
    }
    let password_end = char_run_end(text, user_end + 1, 1, |c| {
        c != '@' && c != '/' && !is_space(c)
    })?;
    if bytes.get(password_end) != Some(&b'@') {
        return None;
    }
    Some(Hit {
        keep_until: user_end,
        end: password_end + 1,
        replacement: ":***REDACTED***@",
    })
}

/// `\beyJ[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\b`
fn jwt(text: &str, start: usize) -> Option<Hit> {
    let bytes = text.as_bytes();
    if !bytes[start..].starts_with(b"eyJ") || !boundary(text, start) {
        return None;
    }
    let mut pos = start + 3;
    for _ in 0..2 {
        let len = run_len(bytes, pos, class_alnum_underscore_dash);
        if len == 0 || bytes.get(pos + len) != Some(&b'.') {
            return None;
        }
        pos += len + 1;
    }
    let longest = run_len(bytes, pos, class_alnum_underscore_dash);
    (1..=longest)
        .rev()
        .map(|len| pos + len)
        .find(|end| boundary(text, *end))
        .map(|end| Hit::redact(start, end))
}
