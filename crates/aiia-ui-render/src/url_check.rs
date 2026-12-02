//! Whether the browser would read an image source as an `http` or `https` URL.
//!
//! The old page asks `new URL(src, window.location.href)` and keeps the image when the
//! protocol is `http:` or `https:`. The page crate runs on the host in tests, where there is
//! no `URL`, so the question is a trait. The app slice passes the browser parser and gets the
//! exact answer. [`HostUrlCheck`] follows the URL standard for the cases that decide the
//! answer, with an `http` page as the base, and is what [`crate::render`] uses.
//!
//! One part is not exact: a host with non-ASCII characters goes through IDNA in the standard,
//! and a table of that mapping does not belong in a page crate. Such a host counts as valid.

use std::borrow::Cow;

use crate::links::split_scheme;

/// Answers whether `new URL(target, page)` succeeds and gives an `http:` or `https:` URL.
pub trait ImageUrlCheck {
    /// `target` is the source text, already trimmed the way the old page trims it.
    fn is_web_url(&self, target: &str) -> bool;
}

impl<F: Fn(&str) -> bool> ImageUrlCheck for F {
    fn is_web_url(&self, target: &str) -> bool {
        self(target)
    }
}

/// The URL check for tests and for hosts without a browser: the URL standard against an
/// `http` base.
#[derive(Debug, Clone, Copy, Default)]
pub struct HostUrlCheck;

impl ImageUrlCheck for HostUrlCheck {
    fn is_web_url(&self, target: &str) -> bool {
        resolves_to_web_url(target)
    }
}

/// What the URL parser works on: the ends lose control characters and spaces, and a tab or a
/// line break is dropped wherever it is.
fn for_the_parser(input: &str) -> Cow<'_, str> {
    let trimmed = input.trim_matches(|ch: char| ch <= ' ');
    if trimmed.contains(['\t', '\n', '\r']) {
        Cow::Owned(
            trimmed
                .chars()
                .filter(|ch| !matches!(ch, '\t' | '\n' | '\r'))
                .collect(),
        )
    } else {
        Cow::Borrowed(trimmed)
    }
}

/// The source has no scheme, or the scheme `http` or `https`. The check of the page decides
/// the rest of the question. This keeps a check that is wrong from letting a scheme that runs
/// code through.
pub(crate) fn names_no_other_scheme(input: &str) -> bool {
    match split_scheme(&for_the_parser(input)) {
        Some((scheme, _)) => {
            scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
        }
        None => true,
    }
}

/// `new URL(input, "http://host/")` gives an `http:` or `https:` URL.
pub fn resolves_to_web_url(input: &str) -> bool {
    let cleaned = for_the_parser(input);
    match split_scheme(&cleaned) {
        Some((scheme, rest)) => match scheme.to_ascii_lowercase().as_str() {
            // The page is an http page: the same scheme reads the rest as a relative
            // reference, another one as an authority.
            "http" => relative(rest),
            "https" => authority(rest.trim_start_matches(['/', '\\'])),
            _ => false,
        },
        None => relative(&cleaned),
    }
}

/// A reference without a scheme: two slashes (either kind) start an authority, anything else
/// is a path on the base.
fn relative(rest: &str) -> bool {
    let mut chars = rest.chars();
    match (chars.next(), chars.next()) {
        (Some('/' | '\\'), Some('/' | '\\')) => authority(rest.trim_start_matches(['/', '\\'])),
        _ => true,
    }
}

fn authority(rest: &str) -> bool {
    let end = rest.find(['/', '\\', '?', '#']).unwrap_or(rest.len());
    let section = &rest[..end];
    let host_port = match section.rfind('@') {
        Some(at) => &section[at + 1..],
        None => section,
    };
    if host_port.is_empty() {
        return false;
    }
    let (host, port) = split_host_port(host_port);
    !host.is_empty() && host_is_valid(host) && port.is_none_or(port_is_valid)
}

fn split_host_port(host_port: &str) -> (&str, Option<&str>) {
    let mut inside_brackets = false;
    for (at, ch) in host_port.char_indices() {
        match ch {
            '[' => inside_brackets = true,
            ']' => inside_brackets = false,
            ':' if !inside_brackets => return (&host_port[..at], Some(&host_port[at + 1..])),
            _ => {}
        }
    }
    (host_port, None)
}

fn port_is_valid(port: &str) -> bool {
    if !port.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    port.bytes()
        .try_fold(0u32, |acc, digit| {
            let next = acc * 10 + u32::from(digit - b'0');
            (next <= 65_535).then_some(next)
        })
        .is_some()
}

fn host_is_valid(host: &str) -> bool {
    if let Some(inner) = host.strip_prefix('[') {
        return inner.strip_suffix(']').is_some_and(ipv6_is_valid);
    }
    let Some(domain) = percent_decode(host) else {
        return false;
    };
    if domain.chars().any(is_forbidden_domain_char) {
        return false;
    }
    let domain = domain.to_ascii_lowercase();
    if ends_in_number(&domain) {
        return ipv4_is_valid(&domain);
    }
    true
}

/// The host after percent decoding, or `None` when the bytes are not UTF-8 (the standard
/// reads them as U+FFFD, which no domain may hold).
fn percent_decode(host: &str) -> Option<String> {
    let bytes = host.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = |offset: usize| {
            bytes
                .get(at + offset)
                .and_then(|byte| char::from(*byte).to_digit(16))
        };
        match (bytes[at], hex(1), hex(2)) {
            (b'%', Some(high), Some(low)) => {
                decoded.push(u8::try_from(high * 16 + low).unwrap_or(0));
                at += 3;
            }
            (byte, _, _) => {
                decoded.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8(decoded).ok()
}

fn is_forbidden_domain_char(ch: char) -> bool {
    matches!(
        ch,
        '\u{0}'
            ..='\u{20}'
                | '#'
                | '%'
                | '/'
                | ':'
                | '<'
                | '>'
                | '?'
                | '@'
                | '['
                | '\\'
                | ']'
                | '^'
                | '|'
                | '\u{7f}'
    )
}

fn ends_in_number(domain: &str) -> bool {
    let mut parts: Vec<&str> = domain.split('.').collect();
    if parts.last() == Some(&"") {
        if parts.len() == 1 {
            return false;
        }
        parts.pop();
    }
    let Some(last) = parts.last() else {
        return false;
    };
    (!last.is_empty() && last.bytes().all(|byte| byte.is_ascii_digit()))
        || ipv4_number(last).is_some()
}

/// The number of one IPv4 part: decimal, `0x` hexadecimal or leading-zero octal. A value that
/// does not fit in 64 bits saturates.
fn ipv4_number(part: &str) -> Option<u64> {
    if part.is_empty() {
        return None;
    }
    let (digits, radix) = if let Some(hex) = part.strip_prefix("0x").or(part.strip_prefix("0X")) {
        (hex, 16)
    } else if part.len() >= 2 && part.starts_with('0') {
        (&part[1..], 8)
    } else {
        (part, 10)
    };
    digits.chars().try_fold(0u64, |acc, ch| {
        let digit = ch.to_digit(radix)?;
        Some(
            acc.saturating_mul(u64::from(radix))
                .saturating_add(u64::from(digit)),
        )
    })
}

fn ipv4_is_valid(domain: &str) -> bool {
    let mut parts: Vec<&str> = domain.split('.').collect();
    if parts.last() == Some(&"") && parts.len() > 1 {
        parts.pop();
    }
    if parts.len() > 4 {
        return false;
    }
    let mut numbers = Vec::with_capacity(parts.len());
    for part in &parts {
        match ipv4_number(part) {
            Some(number) => numbers.push(number),
            None => return false,
        }
    }
    let Some((last, head)) = numbers.split_last() else {
        return false;
    };
    if head.iter().any(|number| *number > 255) {
        return false;
    }
    let shift = 8 * (5 - numbers.len());
    *last < (1u64 << shift)
}

/// The IPv6 syntax of the standard, without the value.
fn ipv6_is_valid(input: &str) -> bool {
    let chars: Vec<char> = input.chars().collect();
    let at = |index: usize| chars.get(index).copied();
    let mut pointer = 0;
    let mut piece_index = 0;
    let mut compress: Option<usize> = None;
    if at(0) == Some(':') {
        if at(1) != Some(':') {
            return false;
        }
        pointer += 2;
        piece_index += 1;
        compress = Some(piece_index);
    }
    while let Some(ch) = at(pointer) {
        if piece_index == 8 {
            return false;
        }
        if ch == ':' {
            if compress.is_some() {
                return false;
            }
            pointer += 1;
            piece_index += 1;
            compress = Some(piece_index);
            continue;
        }
        let mut length = 0;
        while length < 4 && at(pointer).is_some_and(|c| c.is_ascii_hexdigit()) {
            pointer += 1;
            length += 1;
        }
        match at(pointer) {
            Some('.') => {
                if length == 0 {
                    return false;
                }
                pointer -= length;
                if piece_index > 6 {
                    return false;
                }
                let mut numbers_seen = 0;
                while at(pointer).is_some() {
                    if numbers_seen > 0 {
                        if at(pointer) == Some('.') && numbers_seen < 4 {
                            pointer += 1;
                        } else {
                            return false;
                        }
                    }
                    if !at(pointer).is_some_and(|c| c.is_ascii_digit()) {
                        return false;
                    }
                    let mut piece: Option<u32> = None;
                    while let Some(digit) = at(pointer).and_then(|c| c.to_digit(10)) {
                        piece = match piece {
                            None => Some(digit),
                            Some(0) => return false,
                            Some(value) => Some(value * 10 + digit),
                        };
                        if piece.is_some_and(|value| value > 255) {
                            return false;
                        }
                        pointer += 1;
                    }
                    numbers_seen += 1;
                    if numbers_seen == 2 || numbers_seen == 4 {
                        piece_index += 1;
                    }
                }
                if numbers_seen != 4 {
                    return false;
                }
                break;
            }
            Some(':') => {
                pointer += 1;
                if at(pointer).is_none() {
                    return false;
                }
            }
            Some(_) => return false,
            None => {}
        }
        piece_index += 1;
    }
    compress.is_some() || piece_index == 8
}
