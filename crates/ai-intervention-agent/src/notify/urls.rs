//! URL rules of the Bark click link, with the answers CPython gives.
//!
//! A click URL must look like `scheme://text` (`_is_acceptable_bark_click_url`). A page on this
//! machine is no use on a phone, so a loopback URL is dropped (`_bark_url_is_loopback` and
//! `server_config.is_loopback_url`). That last test goes through `urllib.parse.urlparse` and
//! `ipaddress.ip_address`, whose edge cases decide what counts as a host, so both are followed
//! here step by step.

use unicode_normalization::UnicodeNormalization;

use crate::pycompat::{is_space, strip};

/// `_is_acceptable_bark_click_url`: `re.match(r"^[A-Za-z][A-Za-z0-9+.\-]*://\S+$", url)`.
///
/// `$` also matches just before one final newline, so a single trailing `\n` is allowed.
pub fn is_acceptable_bark_click_url(url: &str) -> bool {
    let body = url.strip_suffix('\n').unwrap_or(url);
    let Some(colon) = body.find(':') else {
        return false;
    };
    let scheme = &body[..colon];
    let mut scheme_chars = scheme.chars();
    let scheme_ok = scheme_chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && scheme_chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'));
    let Some(rest) = body[colon..].strip_prefix("://") else {
        return false;
    };
    scheme_ok && !rest.is_empty() && !rest.chars().any(is_space)
}

/// `_bark_url_is_loopback`: only an `http` or `https` URL can be a loopback page.
pub fn bark_url_is_loopback(url: &str) -> bool {
    if url.is_empty() {
        return false;
    }
    let lower = url.to_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return false;
    }
    is_loopback_url(url)
}

/// `server_config.is_loopback_url`: the host is `localhost`, a loopback address or the
/// unspecified address (`0.0.0.0`, `::`). A URL that `urlparse` rejects is not loopback.
pub fn is_loopback_url(url: &str) -> bool {
    let candidate = strip(url);
    if candidate.is_empty() {
        return false;
    }
    let Some(host) = parsed_hostname(candidate) else {
        return false;
    };
    let host = strip(&host).to_lowercase();
    if matches!(host.as_str(), "localhost" | "127.0.0.1" | "::1") {
        return true;
    }
    match ip_address(&host) {
        Some(address) => address.is_loopback() || address.is_unspecified(),
        None => false,
    }
}

/// `urllib.parse.quote(text, safe="")`: every byte but `A-Za-z0-9_.-~` becomes `%XX`.
pub fn quote_component(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// `urlparse(url).hostname`. `None` stands for both a `ValueError` and a missing host, because
/// the caller treats the two alike.
fn parsed_hostname(url: &str) -> Option<String> {
    // urlsplit drops leading control characters and spaces, then every tab and line break.
    let url = url.trim_start_matches(|c: char| c <= ' ');
    let cleaned: String = url
        .chars()
        .filter(|c| !matches!(c, '\t' | '\r' | '\n'))
        .collect();
    let mut rest = cleaned.as_str();
    if let Some(colon) = rest.find(':').filter(|colon| *colon > 0) {
        let scheme = &rest[..colon];
        let starts_with_letter = scheme
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic());
        if starts_with_letter
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
        {
            rest = &rest[colon + 1..];
        }
    }
    let netloc = match rest.strip_prefix("//") {
        Some(after) => &after[..after.find(['/', '?', '#']).unwrap_or(after.len())],
        None => "",
    };
    if netloc.contains('[') != netloc.contains(']') {
        return None;
    }
    if netloc.contains('[') && !bracketed_netloc_is_valid(netloc) {
        return None;
    }
    if !netloc_survives_nfkc(netloc) {
        return None;
    }
    // `_hostinfo`: the part after the last `@`, then the bracketed address or the text up to `:`.
    let host_info = netloc.rsplit_once('@').map_or(netloc, |(_, host)| host);
    let host = match host_info.split_once('[') {
        Some((_, bracketed)) => bracketed
            .split_once(']')
            .map_or(bracketed, |(host, _)| host),
        None => host_info
            .split_once(':')
            .map_or(host_info, |(host, _)| host),
    };
    if host.is_empty() {
        return None;
    }
    // A scoped IPv6 address keeps the case of its zone name.
    Some(match host.split_once('%') {
        Some((address, zone)) => format!("{}%{zone}", address.to_lowercase()),
        None => host.to_lowercase(),
    })
}

/// `_check_bracketed_netloc`: the checks that `urlsplit` makes when a netloc has brackets.
fn bracketed_netloc_is_valid(netloc: &str) -> bool {
    let host_and_port = netloc.rsplit_once('@').map_or(netloc, |(_, host)| host);
    let host = match host_and_port.split_once('[') {
        Some((before, bracketed)) => {
            if !before.is_empty() {
                return false;
            }
            let (host, after) = bracketed.split_once(']').unwrap_or((bracketed, ""));
            if !after.is_empty() && !after.starts_with(':') {
                return false;
            }
            host
        }
        None => host_and_port
            .split_once(':')
            .map_or(host_and_port, |(host, _)| host),
    };
    bracketed_host_is_valid(host)
}

/// `_check_bracketed_host`: an IPvFuture literal, or an IPv6 address.
fn bracketed_host_is_valid(host: &str) -> bool {
    if host.starts_with(['v', 'V']) {
        // `\A[vV][a-fA-F0-9]+\..+\Z`
        let after_v = &host[1..];
        let hex = after_v.chars().take_while(char::is_ascii_hexdigit).count();
        return hex > 0
            && after_v[hex..]
                .strip_prefix('.')
                .is_some_and(|tail| !tail.is_empty());
    }
    matches!(ip_address(host), Some(IpAddress::V6(_)))
}

/// `_checknetloc`: a non-ASCII netloc is rejected when NFKC turns a character into one of
/// `/ ? # @ :`.
fn netloc_survives_nfkc(netloc: &str) -> bool {
    if netloc.is_ascii() {
        return true;
    }
    let plain: String = netloc
        .chars()
        .filter(|c| !matches!(c, '@' | ':' | '#' | '?'))
        .collect();
    let normalized: String = plain.nfkc().collect();
    if plain == normalized {
        return true;
    }
    !normalized.contains(['/', '?', '#', '@', ':'])
}

/// The two address kinds of `ipaddress.ip_address`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IpAddress {
    V4(u32),
    V6(u128),
}

impl IpAddress {
    fn is_loopback(self) -> bool {
        match self {
            Self::V4(ip) => ip >> 24 == 127,
            Self::V6(ip) => match mapped_v4(ip) {
                Some(v4) => Self::V4(v4).is_loopback(),
                None => ip == 1,
            },
        }
    }

    fn is_unspecified(self) -> bool {
        match self {
            Self::V4(ip) => ip == 0,
            Self::V6(ip) => match mapped_v4(ip) {
                Some(v4) => Self::V4(v4).is_unspecified(),
                None => ip == 0,
            },
        }
    }
}

/// `IPv6Address.ipv4_mapped`: the low 32 bits of `::ffff:a.b.c.d`.
fn mapped_v4(ip: u128) -> Option<u32> {
    (ip >> 32 == 0xFFFF).then(|| u32::try_from(ip & 0xFFFF_FFFF).unwrap_or_default())
}

/// `ipaddress.ip_address(text)` for a string, with the rules of Python 3.13.
fn ip_address(text: &str) -> Option<IpAddress> {
    if let Some(ip) = ipv4_from_str(text) {
        return Some(IpAddress::V4(ip));
    }
    ipv6_from_str(text).map(IpAddress::V6)
}

/// `ipaddress.IPv4Address(text)`: four decimal octets, no leading zeros, no `/`.
pub(super) fn ipv4_from_str(text: &str) -> Option<u32> {
    if text.contains('/') || text.is_empty() {
        return None;
    }
    let octets: Vec<&str> = text.split('.').collect();
    if octets.len() != 4 {
        return None;
    }
    let mut ip: u32 = 0;
    for octet in octets {
        ip = (ip << 8) | ipv4_octet(octet)?;
    }
    Some(ip)
}

fn ipv4_octet(text: &str) -> Option<u32> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) || text.len() > 3 {
        return None;
    }
    // Leading zeros are refused, as glibc's inet_pton does.
    if text != "0" && text.starts_with('0') {
        return None;
    }
    text.parse::<u32>().ok().filter(|octet| *octet <= 255)
}

/// `ipaddress.IPv6Address(text)`: with the scope id rules of Python 3.13.
pub(super) fn ipv6_from_str(text: &str) -> Option<u128> {
    if text.contains('/') {
        return None;
    }
    let address = match text.split_once('%') {
        None => text,
        Some((_, zone)) if zone.is_empty() || zone.contains('%') => return None,
        Some((address, _)) => address,
    };
    ipv6_int(address)
}

fn ipv6_int(text: &str) -> Option<u128> {
    const HEXTET_COUNT: usize = 8;
    if text.is_empty() || text.chars().count() > 45 {
        return None;
    }
    // One part more than needed, so that an overlong address fails the count below.
    let mut parts: Vec<String> = text
        .splitn(HEXTET_COUNT + 2, ':')
        .map(str::to_owned)
        .collect();
    if parts.len() < 3 {
        return None;
    }
    if parts.last()?.contains('.') {
        let ipv4 = ipv4_from_str(&parts.pop()?)?;
        parts.push(format!("{:x}", (ipv4 >> 16) & 0xFFFF));
        parts.push(format!("{:x}", ipv4 & 0xFFFF));
    }
    if parts.len() > HEXTET_COUNT + 1 {
        return None;
    }
    let last = parts.len() - 1;
    // A `::` is an empty part that is not at either end.
    let mut skip_index = None;
    for (index, part) in parts.iter().enumerate().take(last).skip(1) {
        if part.is_empty() {
            if skip_index.is_some() {
                return None;
            }
            skip_index = Some(index);
        }
    }
    let (parts_hi, parts_lo, parts_skipped);
    if let Some(skip) = skip_index {
        let mut hi = skip;
        let mut lo = parts.len() - skip - 1;
        if parts[0].is_empty() {
            hi -= 1;
            if hi != 0 {
                return None;
            }
        }
        if parts[last].is_empty() {
            lo -= 1;
            if lo != 0 {
                return None;
            }
        }
        let skipped = HEXTET_COUNT
            .checked_sub(hi + lo)
            .filter(|skipped| *skipped >= 1)?;
        (parts_hi, parts_lo, parts_skipped) = (hi, lo, skipped);
    } else {
        if parts.len() != HEXTET_COUNT || parts[0].is_empty() || parts[last].is_empty() {
            return None;
        }
        (parts_hi, parts_lo, parts_skipped) = (parts.len(), 0, 0);
    }
    let mut ip: u128 = 0;
    for part in &parts[..parts_hi] {
        ip = (ip << 16) | u128::from(hextet(part)?);
    }
    let shift = u32::try_from(16 * parts_skipped).ok()?;
    // Nothing has been read when the whole address is `::`, and 0 shifted by 128 is 0.
    ip = ip.checked_shl(shift).unwrap_or(0);
    for part in &parts[parts.len() - parts_lo..] {
        ip = (ip << 16) | u128::from(hextet(part)?);
    }
    Some(ip)
}

fn hextet(text: &str) -> Option<u16> {
    if text.is_empty() || text.len() > 4 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u16::from_str_radix(text, 16).ok()
}
