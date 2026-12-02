//! Addresses of the Web UI and the check that a URL points at this machine.
//!
//! The base URL is built from the configured host and port. The loopback check follows
//! Python's `urlparse` and `ipaddress`, because the decision whether to send the API token
//! and whether a link is useful to another device depends on how those parse odd input.

use super::nfkc_table::NFKC_URL_DELIMITERS;
use crate::pycompat::strip;

/// The address a client can connect to. A wildcard listen address becomes `localhost`.
///
/// The result is a host for a socket call, so an IPv6 literal has no brackets.
pub fn get_target_host(host: &str) -> &str {
    if matches!(host, "0.0.0.0" | "::") {
        "localhost"
    } else {
        host
    }
}

/// A host as it is written in a URL: an IPv6 literal gets brackets.
pub fn format_url_host(host: &str) -> String {
    if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.to_string()
    }
}

/// `http://<host>:<port>` for the Web UI, as the MCP process reaches it.
pub fn get_target_base_url(host: &str, port: i64) -> String {
    format!("http://{}:{port}", format_url_host(get_target_host(host)))
}

/// `ipaddress.IPv4Address(text)`: four decimal octets, no leading zeros.
fn parse_ipv4(text: &str) -> Option<u32> {
    if text.is_empty() || text.contains('/') {
        return None;
    }
    let octets: Vec<&str> = text.split('.').collect();
    if octets.len() != 4 {
        return None;
    }
    let mut value = 0u32;
    for octet in octets {
        if octet.is_empty()
            || !octet.bytes().all(|b| b.is_ascii_digit())
            || octet.len() > 3
            || (octet != "0" && octet.starts_with('0'))
        {
            return None;
        }
        let number: u32 = octet.parse().ok()?;
        if number > 255 {
            return None;
        }
        value = (value << 8) | number;
    }
    Some(value)
}

fn parse_hextet(text: &str) -> Option<u128> {
    if text.is_empty() || text.len() > 4 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u128::from_str_radix(text, 16).ok()
}

/// `ipaddress.IPv6Address(text)`, with the optional `%scope`.
fn parse_ipv6(text: &str) -> Option<u128> {
    if text.contains('/') {
        return None;
    }
    let address = match text.split_once('%') {
        Some((_, scope)) if scope.is_empty() || scope.contains('%') => return None,
        Some((address, _)) => address,
        None => text,
    };
    if address.is_empty() || address.chars().count() > 45 {
        return None;
    }
    const HEXTETS: usize = 8;
    let mut parts: Vec<String> = address
        .splitn(HEXTETS + 2, ':')
        .map(str::to_string)
        .collect();
    if parts.len() < 3 {
        return None;
    }
    if parts.last().is_some_and(|last| last.contains('.')) {
        let last = parts.pop()?;
        let ipv4 = parse_ipv4(&last)?;
        parts.push(format!("{:x}", (ipv4 >> 16) & 0xffff));
        parts.push(format!("{:x}", ipv4 & 0xffff));
    }
    if parts.len() > HEXTETS + 1 {
        return None;
    }
    let mut skip_index = None;
    for (index, part) in parts.iter().enumerate().take(parts.len() - 1).skip(1) {
        if part.is_empty() {
            if skip_index.is_some() {
                return None;
            }
            skip_index = Some(index);
        }
    }
    let (parts_hi, parts_lo, skipped) = if let Some(skip) = skip_index {
        let mut hi = skip;
        let mut lo = parts.len() - skip - 1;
        if parts[0].is_empty() {
            hi -= 1;
            if hi != 0 {
                return None;
            }
        }
        if parts[parts.len() - 1].is_empty() {
            lo -= 1;
            if lo != 0 {
                return None;
            }
        }
        let skipped = HEXTETS.checked_sub(hi + lo)?;
        if skipped < 1 {
            return None;
        }
        (hi, lo, skipped)
    } else {
        if parts.len() != HEXTETS || parts[0].is_empty() || parts[parts.len() - 1].is_empty() {
            return None;
        }
        (parts.len(), 0, 0)
    };
    let mut value = 0u128;
    for part in &parts[..parts_hi] {
        value = (value << 16) | parse_hextet(part)?;
    }
    // Shifting a zero value by the whole width, as in `::`, leaves zero.
    value = value.checked_shl(16 * skipped as u32).unwrap_or(0);
    for part in &parts[parts.len() - parts_lo..] {
        value = (value << 16) | parse_hextet(part)?;
    }
    Some(value)
}

/// What `ip_address(text)` makes of the text, as far as the loopback check needs it.
enum Address {
    V4(u32),
    V6(u128),
}

fn parse_ip(text: &str) -> Option<Address> {
    parse_ipv4(text)
        .map(Address::V4)
        .or_else(|| parse_ipv6(text).map(Address::V6))
}

impl Address {
    /// The IPv4 address inside an IPv4-mapped IPv6 address.
    fn mapped(&self) -> Option<u32> {
        match self {
            Self::V6(value) if (value >> 32) == 0xffff => Some((value & 0xffff_ffff) as u32),
            _ => None,
        }
    }

    /// The IPv4 address that decides: the mapped one of an IPv6 address, or the address itself.
    fn v4(&self) -> Option<u32> {
        match self {
            Self::V4(value) => Some(*value),
            Self::V6(_) => self.mapped(),
        }
    }

    fn is_loopback(&self) -> bool {
        match (self.v4(), self) {
            (Some(v4), _) => v4 >> 24 == 127,
            (None, Self::V6(value)) => *value == 1,
            (None, Self::V4(_)) => false,
        }
    }

    fn is_unspecified(&self) -> bool {
        match (self.v4(), self) {
            (Some(v4), _) => v4 == 0,
            (None, Self::V6(value)) => *value == 0,
            (None, Self::V4(_)) => false,
        }
    }

    fn is_loopback_or_unspecified(&self) -> bool {
        self.is_loopback() || self.is_unspecified()
    }
}

/// `is_loopback_address` of the token wall: is the text `localhost` or a loopback address?
pub fn is_loopback_address_text(value: &str) -> bool {
    let text = strip(value).to_lowercase();
    text == "localhost" || parse_ip(&text).is_some_and(|address| address.is_loopback())
}

/// `bind_host_is_wildcard`: does a Web UI on this host listen on every address?
pub fn is_wildcard_host(host: &str) -> bool {
    let text = strip(host).trim_matches(['[', ']']);
    text.is_empty() || parse_ip(text).is_some_and(|address| address.is_unspecified())
}

/// `urlsplit`'s check that a bracketed host is an IPv6 address or an IPvFuture literal.
fn bracketed_host_is_valid(host: &str) -> bool {
    if host.starts_with(['v', 'V']) {
        let rest = &host[1..];
        let digits = rest.bytes().take_while(u8::is_ascii_hexdigit).count();
        return digits > 0
            && rest[digits..]
                .strip_prefix('.')
                .is_some_and(|tail| !tail.is_empty() && !tail.contains('\n'));
    }
    matches!(parse_ip(host), Some(Address::V6(_)))
}

/// The same check for a netloc that holds both brackets, as `urlsplit` makes it.
fn netloc_brackets_are_valid(netloc: &str) -> bool {
    let host_and_port = netloc.rsplit_once('@').map_or(netloc, |(_, rest)| rest);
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
            .map_or(host_and_port, |(h, _)| h),
    };
    bracketed_host_is_valid(host)
}

/// `urlsplit`'s refusal of a non-ASCII host whose NFKC form would hold a URL delimiter.
fn netloc_survives_nfkc(netloc: &str) -> bool {
    if netloc.is_ascii() {
        return true;
    }
    !netloc
        .chars()
        .filter(|c| !matches!(c, '@' | ':' | '#' | '?'))
        .any(|c| NFKC_URL_DELIMITERS.binary_search(&u32::from(c)).is_ok())
}

/// `urlparse(url).hostname`, or `None` where Python has no host or raises `ValueError`.
fn url_hostname(url: &str) -> Option<String> {
    let mut text: String = url.trim_start_matches(|c: char| c <= ' ').to_string();
    text.retain(|c| !matches!(c, '\t' | '\r' | '\n'));

    let mut rest: &str = &text;
    if let Some(colon) = rest.find(':')
        && colon > 0
        && rest
            .chars()
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic())
        && rest[..colon]
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    {
        rest = &rest[colon + 1..];
    }

    let netloc = match rest.strip_prefix("//") {
        Some(after) => {
            let end = after.find(['/', '?', '#']).unwrap_or(after.len());
            &after[..end]
        }
        None => "",
    };
    if !netloc.is_empty() {
        let open = netloc.contains('[');
        let close = netloc.contains(']');
        if open != close {
            return None;
        }
        if open && !netloc_brackets_are_valid(netloc) {
            return None;
        }
    }
    if !netloc_survives_nfkc(netloc) {
        return None;
    }

    let host_info = netloc.rsplit_once('@').map_or(netloc, |(_, rest)| rest);
    let hostname = match host_info.split_once('[') {
        Some((_, bracketed)) => bracketed.split_once(']').map_or(bracketed, |(h, _)| h),
        None => host_info.split_once(':').map_or(host_info, |(h, _)| h),
    };
    if hostname.is_empty() {
        return None;
    }
    let (name, zone) = match hostname.split_once('%') {
        Some((name, zone)) => (name.to_lowercase(), format!("%{zone}")),
        None => (hostname.to_lowercase(), String::new()),
    };
    Some(format!("{name}{zone}"))
}

/// Whether the URL's host is this machine: `localhost`, a loopback address, or the
/// unspecified address a server listens on.
pub fn is_loopback_url(url: &str) -> bool {
    let candidate = strip(url);
    if candidate.is_empty() {
        return false;
    }
    let Some(hostname) = url_hostname(candidate) else {
        return false;
    };
    let host = strip(&hostname).to_lowercase();
    if matches!(host.as_str(), "localhost" | "127.0.0.1" | "::1") {
        return true;
    }
    parse_ip(&host).is_some_and(|address| address.is_loopback_or_unspecified())
}
