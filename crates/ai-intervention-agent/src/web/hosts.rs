//! The `Host` header: which values the Web UI answers to.
//!
//! This is the trusted-host half of `web_ui_security.py` and Werkzeug's `host_is_trusted` and
//! `get_host`, as the Web UI runs them (Werkzeug 3.1.9 with the IPv6 wrapper of
//! `ensure_ipv6_trusted_hosts_support`). The check defends against DNS rebinding: a page of another
//! site that points its own domain name at this computer sends that name in `Host`.

use std::net::IpAddr;
use std::sync::Arc;

use crate::pycompat;

use super::access::bind_host_is_wildcard;
use super::net::PyIp;
use super::urlsplit::urlsplit;

/// What `web_ui.mdns.hostname` is when nothing else is said.
pub const MDNS_DEFAULT_HOSTNAME: &str = "ai.local";

const WILDCARD_BIND_HOSTS: [&str; 3] = ["0.0.0.0", "::", "[::]"];
const LOOPBACK_TRUSTED_HOSTS: [&str; 3] = ["localhost", "127.0.0.1", "[::1]"];

/// The code points for which Python's `str.isdigit()` is true: the decimal digits, the superscripts
/// and the circled digits. Unicode 15.1, the version of the Python 3.13 that the Web UI ran on. The
/// list comes from `tools/golden/vectors/web_hosts.py`, and a test compares it code point by code
/// point.
const DIGIT_RANGES: [(u32, u32); 83] = [
    (0x0030, 0x0039),
    (0x00B2, 0x00B3),
    (0x00B9, 0x00B9),
    (0x0660, 0x0669),
    (0x06F0, 0x06F9),
    (0x07C0, 0x07C9),
    (0x0966, 0x096F),
    (0x09E6, 0x09EF),
    (0x0A66, 0x0A6F),
    (0x0AE6, 0x0AEF),
    (0x0B66, 0x0B6F),
    (0x0BE6, 0x0BEF),
    (0x0C66, 0x0C6F),
    (0x0CE6, 0x0CEF),
    (0x0D66, 0x0D6F),
    (0x0DE6, 0x0DEF),
    (0x0E50, 0x0E59),
    (0x0ED0, 0x0ED9),
    (0x0F20, 0x0F29),
    (0x1040, 0x1049),
    (0x1090, 0x1099),
    (0x1369, 0x1371),
    (0x17E0, 0x17E9),
    (0x1810, 0x1819),
    (0x1946, 0x194F),
    (0x19D0, 0x19DA),
    (0x1A80, 0x1A89),
    (0x1A90, 0x1A99),
    (0x1B50, 0x1B59),
    (0x1BB0, 0x1BB9),
    (0x1C40, 0x1C49),
    (0x1C50, 0x1C59),
    (0x2070, 0x2070),
    (0x2074, 0x2079),
    (0x2080, 0x2089),
    (0x2460, 0x2468),
    (0x2474, 0x247C),
    (0x2488, 0x2490),
    (0x24EA, 0x24EA),
    (0x24F5, 0x24FD),
    (0x24FF, 0x24FF),
    (0x2776, 0x277E),
    (0x2780, 0x2788),
    (0x278A, 0x2792),
    (0xA620, 0xA629),
    (0xA8D0, 0xA8D9),
    (0xA900, 0xA909),
    (0xA9D0, 0xA9D9),
    (0xA9F0, 0xA9F9),
    (0xAA50, 0xAA59),
    (0xABF0, 0xABF9),
    (0xFF10, 0xFF19),
    (0x104A0, 0x104A9),
    (0x10A40, 0x10A43),
    (0x10D30, 0x10D39),
    (0x10E60, 0x10E68),
    (0x11052, 0x1105A),
    (0x11066, 0x1106F),
    (0x110F0, 0x110F9),
    (0x11136, 0x1113F),
    (0x111D0, 0x111D9),
    (0x112F0, 0x112F9),
    (0x11450, 0x11459),
    (0x114D0, 0x114D9),
    (0x11650, 0x11659),
    (0x116C0, 0x116C9),
    (0x11730, 0x11739),
    (0x118E0, 0x118E9),
    (0x11950, 0x11959),
    (0x11C50, 0x11C59),
    (0x11D50, 0x11D59),
    (0x11DA0, 0x11DA9),
    (0x11F50, 0x11F59),
    (0x16A60, 0x16A69),
    (0x16AC0, 0x16AC9),
    (0x16B50, 0x16B59),
    (0x1D7CE, 0x1D7FF),
    (0x1E140, 0x1E149),
    (0x1E2F0, 0x1E2F9),
    (0x1E4F0, 0x1E4F9),
    (0x1E950, 0x1E959),
    (0x1F100, 0x1F10A),
    (0x1FBF0, 0x1FBF9),
];

/// `str.isdigit()` for one character.
pub fn is_digit(c: char) -> bool {
    let code = u32::from(c);
    DIGIT_RANGES
        .binary_search_by(|&(first, last)| {
            if code < first {
                std::cmp::Ordering::Greater
            } else if code > last {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

/// `normalize_mdns_hostname` for a text value: trimmed, no trailing dot, `.local` when it has no
/// dot.
pub fn normalize_mdns_hostname(value: &str) -> String {
    let hostname = pycompat::strip(value);
    if hostname.is_empty() {
        return MDNS_DEFAULT_HOSTNAME.to_owned();
    }
    let hostname = hostname.strip_suffix('.').unwrap_or(hostname);
    if hostname.contains('.') {
        hostname.to_owned()
    } else {
        format!("{hostname}.local")
    }
}

/// `_normalize_trusted_host_candidate`: a host name, an IP literal, `host:port`, a bracketed IPv6
/// literal or an absolute URL, as the exact `Host` value that the check compares with. `None` for
/// anything that cannot be a trusted host, such as a wildcard or a listen address.
pub fn normalize_trusted_host_candidate(value: &str) -> Option<String> {
    let raw = pycompat::strip(value);
    if raw.is_empty() {
        return None;
    }
    let host: String = if raw.contains("://") {
        urlsplit(raw).ok()?.hostname().unwrap_or_default()
    } else if raw.starts_with('[') {
        let end = raw.find(']')?;
        raw[1..end].to_owned()
    } else if raw.matches(':').count() == 1 {
        let (maybe_host, maybe_port) = raw.rsplit_once(':')?;
        let is_port = !maybe_port.is_empty() && maybe_port.chars().all(is_digit);
        let chosen = if is_port { maybe_host } else { raw };
        chosen.to_owned()
    } else {
        raw.to_owned()
    };
    let host = pycompat::strip(&host).to_lowercase();
    if host.is_empty() || host.starts_with('.') {
        return None;
    }
    let host = host.trim_end_matches('.');
    if host.contains('*') || WILDCARD_BIND_HOSTS.contains(&host) {
        return None;
    }
    match PyIp::parse(host) {
        None => Some(host.to_owned()),
        Some(ip) if ip.is_unspecified() => None,
        Some(ip) if ip.is_v6() => Some(format!("[{ip}]")),
        Some(ip) => Some(ip.to_string()),
    }
}

/// `_address_as_host`: a network card address spelled as a `Host` value. The zone of a link-local
/// address is cut off. Loopback, unspecified and multicast addresses are left out.
fn address_as_host(text: &str) -> Option<String> {
    let without_zone = text.split_once('%').map_or(text, |(address, _)| address);
    let address = PyIp::parse(without_zone)?;
    if address.is_unspecified() || address.is_loopback() || address.is_multicast() {
        return None;
    }
    Some(if address.is_v6() {
        format!("[{address}]")
    } else {
        address.to_string()
    })
}

/// The IP addresses that this computer's network cards have right now.
pub trait NetworkCards: Send + Sync {
    /// Each address as text. A zone (`fe80::1%en0`) may stay on it.
    fn addresses(&self) -> Vec<String>;
}

/// The operating system's answer. A list that cannot be read is empty, so nothing extra is trusted.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemCards;

impl NetworkCards for SystemCards {
    fn addresses(&self) -> Vec<String> {
        match if_addrs::get_if_addrs() {
            Ok(interfaces) => interfaces
                .iter()
                .map(|interface| match interface.ip() {
                    IpAddr::V4(v4) => v4.to_string(),
                    IpAddr::V6(v6) => v6.to_string(),
                })
                .collect(),
            Err(_) => Vec::new(),
        }
    }
}

/// A fixed list of addresses, for tests that must give the same answer on every computer. An
/// empty list is a computer with no card that the Web UI would trust.
#[derive(Debug, Clone, Default)]
pub struct FixedCards(pub Vec<String>);

impl NetworkCards for FixedCards {
    fn addresses(&self) -> Vec<String> {
        self.0.clone()
    }
}

/// `this_computer_hosts`: the card addresses as `Host` values, each once, in the order found.
pub fn this_computer_hosts(cards: &dyn NetworkCards) -> Vec<String> {
    let mut hosts: Vec<String> = Vec::new();
    for address in cards.addresses() {
        if let Some(host) = address_as_host(&address)
            && !hosts.contains(&host)
        {
            hosts.push(host);
        }
    }
    hosts
}

/// `is_network_card_address`: does one of this computer's cards have this address now? A client
/// with such an address is a program on this computer, because the kernel sends from the address
/// that the program connected to. Loopback answers `false` here.
pub fn is_network_card_address(value: &str, cards: &dyn NetworkCards) -> bool {
    let text = pycompat::strip(value);
    let text = text.split_once('%').map_or(text, |(address, _)| address);
    let Some(address) = PyIp::parse(text) else {
        return false;
    };
    let address = address.ipv4_mapped().unwrap_or(address);
    match address_as_host(&address.to_string()) {
        Some(host) => this_computer_hosts(cards).contains(&host),
        None => false,
    }
}

/// `TrustedHosts`: the `Host` values the Web UI answers to. The fixed names come first. On a Web UI
/// that listens on every address the card addresses follow, read when asked: an address gained
/// after a Wi-Fi switch counts at once, and one given up counts no more.
#[derive(Clone)]
pub struct TrustedHosts {
    names: Vec<String>,
    this_computer: bool,
    cards: Arc<dyn NetworkCards>,
}

impl std::fmt::Debug for TrustedHosts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TrustedHosts")
            .field("names", &self.names)
            .field("this_computer", &self.this_computer)
            .finish()
    }
}

impl TrustedHosts {
    /// The list is never empty: an empty list of trusted hosts would trust every `Host`.
    pub fn new(
        names: Vec<String>,
        this_computer: bool,
        cards: Arc<dyn NetworkCards>,
    ) -> Option<Self> {
        if names.is_empty() {
            return None;
        }
        Some(Self {
            names,
            this_computer,
            cards,
        })
    }

    pub fn names(&self) -> &[String] {
        &self.names
    }

    pub fn this_computer(&self) -> bool {
        self.this_computer
    }

    /// The fixed names, then the card addresses when those count. The card list is read only after
    /// the fixed names did not match.
    fn any_entry<E>(&self, mut test: impl FnMut(&str) -> Result<bool, E>) -> Result<bool, E> {
        for name in &self.names {
            if test(name)? {
                return Ok(true);
            }
        }
        if self.this_computer {
            for host in this_computer_hosts(self.cards.as_ref()) {
                if test(&host)? {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}

/// `build_trusted_hosts`: the loopback names, the bind address, the mDNS name, the host of
/// `external_base_url` and the configured entries. A Web UI that listens on every address also
/// trusts the card addresses.
pub fn build_trusted_hosts(
    host: &str,
    mdns_hostname: &str,
    external_base_url: &str,
    configured_trusted_hosts: &[String],
    cards: Arc<dyn NetworkCards>,
) -> TrustedHosts {
    let mut candidates: Vec<String> = LOOPBACK_TRUSTED_HOSTS.map(String::from).to_vec();
    candidates.push(host.to_owned());
    let normalized_mdns = normalize_mdns_hostname(mdns_hostname);
    if !normalized_mdns.is_empty() {
        candidates.push(normalized_mdns);
    }
    if !external_base_url.is_empty() {
        candidates.push(external_base_url.to_owned());
    }
    candidates.extend(configured_trusted_hosts.iter().cloned());

    let mut names: Vec<String> = Vec::new();
    for candidate in &candidates {
        if let Some(normalized) = normalize_trusted_host_candidate(candidate)
            && !names.contains(&normalized)
        {
            names.push(normalized);
        }
    }
    TrustedHosts::new(names, bind_host_is_wildcard(host), cards)
        .expect("the loopback names are always there")
}

/// The `idna` codec refused a trusted-host entry: an empty label, a label of 64 characters or
/// more, or a character that nameprep forbids. Python raises `UnicodeEncodeError`, and
/// `host_is_trusted` answers `False` at that entry, even when a later entry would match.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct IdnaRefusal;

/// `ref.encode("idna").decode("ascii")` for a text that has no colon.
fn idna_encode(text: &str) -> Result<String, IdnaRefusal> {
    if text.is_empty() {
        return Ok(String::new());
    }
    if text.is_ascii() {
        let labels: Vec<&str> = text.split('.').collect();
        let (last, front) = labels.split_last().expect("split gives one piece at least");
        if front
            .iter()
            .any(|label| label.is_empty() || label.len() >= 64)
            || last.len() >= 64
        {
            return Err(IdnaRefusal);
        }
        return Ok(text.to_owned());
    }
    let mut labels: Vec<&str> = text
        .split(['.', '\u{3002}', '\u{ff0e}', '\u{ff61}'])
        .collect();
    let trailing_dot = labels.last().is_some_and(|label| label.is_empty());
    if trailing_dot {
        labels.pop();
    }
    let mut encoded: Vec<String> = Vec::new();
    for label in labels {
        encoded.push(label_to_ascii(label)?);
    }
    let mut result = encoded.join(".");
    if trailing_dot {
        result.push('.');
    }
    Ok(result)
}

/// `ToASCII` for one label. Python follows IDNA 2003 (nameprep, then Punycode). UTS 46 agrees
/// with it except for four characters, which are mapped here the way nameprep maps them: `ß`
/// becomes `ss`, the final sigma becomes sigma, and the two joiners vanish.
fn label_to_ascii(label: &str) -> Result<String, IdnaRefusal> {
    let ascii = if label.is_ascii() {
        label.to_owned()
    } else {
        let mapped: String = label
            .chars()
            .flat_map(|c| match c {
                'ß' => "ss".chars().collect::<Vec<_>>(),
                'ς' => vec!['σ'],
                '\u{200c}' | '\u{200d}' => Vec::new(),
                other => vec![other],
            })
            .collect();
        idna::domain_to_ascii(&mapped).map_err(|_| IdnaRefusal)?
    };
    if ascii.is_empty() || ascii.len() >= 64 {
        return Err(IdnaRefusal);
    }
    Ok(ascii)
}

/// Werkzeug's `_host_re`: a domain or IPv4 address, or an IPv6 literal in brackets, then an
/// optional port. Returns the host part and the port text. Only characters are checked here.
fn split_host(hostname: &str) -> Option<(&str, Option<&str>)> {
    let (host, rest) = if hostname.starts_with('[') {
        let close = hostname.find(']')?;
        let inner = &hostname[1..close];
        let first_non_hex = inner
            .bytes()
            .position(|b| !b.is_ascii_hexdigit())
            .unwrap_or(inner.len());
        let after_colon = inner[first_non_hex..].strip_prefix(':')?;
        let tail_ok = !after_colon.is_empty()
            && after_colon
                .bytes()
                .all(|b| b.is_ascii_hexdigit() || b == b'.' || b == b':');
        if !tail_ok {
            return None;
        }
        hostname.split_at(close + 1)
    } else {
        let end = hostname.find(':').unwrap_or(hostname.len());
        let domain = &hostname[..end];
        let domain_ok = !domain.is_empty()
            && domain
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
        if !domain_ok {
            return None;
        }
        hostname.split_at(end)
    };
    if rest.is_empty() {
        return Some((host, None));
    }
    let port = rest.strip_prefix(':')?;
    let mut digits = port.bytes();
    let first_ok = digits.next().is_some_and(|b| (b'1'..=b'9').contains(&b));
    if !first_ok || port.len() > 5 || !port.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((host, Some(port)))
}

/// Werkzeug's `host_is_trusted(hostname, None)`: the host part when the value is made of valid
/// characters and has a valid port.
fn well_formed_host(hostname: &str) -> Option<&str> {
    if hostname.is_empty() {
        return None;
    }
    let (host, port) = split_host(hostname)?;
    let port_ok = port.is_none_or(|p| p.parse::<u32>().is_ok_and(|p| (1..=65535).contains(&p)));
    port_ok.then_some(host)
}

/// `_bracketed_address`: the address inside a leading `[...]`; anything after `]` is ignored.
fn bracketed_address(value: &str) -> Option<PyIp> {
    let rest = value.strip_prefix('[')?;
    let end = rest.find(']')?;
    PyIp::parse(&rest[..end])
}

/// `host_is_trusted` with the IPv6 wrapper: is `hostname` (`host` or `host:port`) one of the
/// trusted hosts? The comparison is case-sensitive. The port is ignored. A bracketed IPv6 literal
/// matches a bracketed entry that names the same address.
pub fn host_is_trusted(hostname: &str, trusted: &TrustedHosts) -> bool {
    let Some(host) = well_formed_host(hostname) else {
        return false;
    };
    // Werkzeug's own scan stops at the first entry that the idna codec refuses, with `False`.
    let matched = trusted
        .any_entry(|entry| {
            let (reference, suffix_match) = match entry.strip_prefix('.') {
                Some(rest) => (rest, true),
                None => (entry, false),
            };
            let before_colon = reference
                .split_once(':')
                .map_or(reference, |(name, _)| name);
            let reference = idna_encode(before_colon)?;
            Ok::<_, IdnaRefusal>(
                reference == host || (suffix_match && host.ends_with(&format!(".{reference}"))),
            )
        })
        .unwrap_or(false);
    if matched {
        return true;
    }
    // The host is well formed here. A bracketed IPv6 literal may still name an entry's address.
    let Some(host_address) = bracketed_address(hostname) else {
        return false;
    };
    trusted
        .any_entry(|entry| {
            Ok::<_, IdnaRefusal>(bracketed_address(entry).is_some_and(|a| a == host_address))
        })
        .unwrap_or(false)
}

/// Werkzeug's `SecurityError`: the `Host` is not one the Web UI answers to. The request fails with
/// 400. The text is the host as Werkzeug names it in the message, without a trailing `:80`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UntrustedHost(pub String);

impl UntrustedHost {
    /// The message of the error: `Host {host!r} is not trusted.`
    pub fn description(&self) -> String {
        format!("Host {} is not trusted.", python_repr(&self.0))
    }
}

/// `repr(text)` of a Python `str`. The quote is `'` unless the text has a `'` and no `"`. A
/// character that Python does not call printable is written as an escape.
fn python_repr(text: &str) -> String {
    use unicode_general_category::{GeneralCategory as Category, get_general_category};

    let quote = if text.contains('\'') && !text.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::with_capacity(text.len() + 2);
    out.push(quote);
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            ' ' => out.push(' '),
            c => {
                let printable = !matches!(
                    get_general_category(c),
                    Category::Control
                        | Category::Format
                        | Category::Surrogate
                        | Category::PrivateUse
                        | Category::Unassigned
                        | Category::LineSeparator
                        | Category::ParagraphSeparator
                        | Category::SpaceSeparator
                );
                let code = u32::from(c);
                if printable {
                    out.push(c);
                } else if code <= 0xff {
                    out.push_str(&format!("\\x{code:02x}"));
                } else if code <= 0xffff {
                    out.push_str(&format!("\\u{code:04x}"));
                } else {
                    out.push_str(&format!("\\U{code:08x}"));
                }
            }
        }
    }
    out.push(quote);
    out
}

/// `get_host("http", host_header, server, trusted_hosts)`: the `host:port` of the request, without
/// `:80`. The `Host` header wins. Without one the server's own address is used.
pub fn get_host(
    host_header: Option<&str>,
    server: (&str, u16),
    trusted: &TrustedHosts,
) -> Result<String, UntrustedHost> {
    let host = match host_header {
        Some(header) => header.to_owned(),
        None => {
            let (name, port) = server;
            // An IPv6 server name has colons and no brackets. A domain or IPv4 address has no colon.
            let name = if name.contains(':') && !name.starts_with('[') {
                format!("[{name}]")
            } else {
                name.to_owned()
            };
            format!("{name}:{port}")
        }
    };
    let host = host.strip_suffix(":80").unwrap_or(&host).to_owned();
    if host_is_trusted(&host, trusted) {
        Ok(host)
    } else {
        Err(UntrustedHost(host))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeCards(Vec<&'static str>);

    impl NetworkCards for FakeCards {
        fn addresses(&self) -> Vec<String> {
            self.0.iter().map(|s| (*s).to_owned()).collect()
        }
    }

    fn cards(list: &[&'static str]) -> Arc<dyn NetworkCards> {
        Arc::new(FakeCards(list.to_vec()))
    }

    fn trusted(extra: &[&str], bind: &str, cards: &[&'static str]) -> TrustedHosts {
        let configured: Vec<String> = extra.iter().map(|s| (*s).to_owned()).collect();
        build_trusted_hosts(
            bind,
            MDNS_DEFAULT_HOSTNAME,
            "",
            &configured,
            self::cards(cards),
        )
    }

    #[test]
    fn candidates_are_written_as_the_host_header_shows_them() {
        let n = normalize_trusted_host_candidate;
        assert_eq!(n("Example.COM.").as_deref(), Some("example.com"));
        assert_eq!(n("example.com:8080").as_deref(), Some("example.com"));
        assert_eq!(
            n("https://AI.example.com:8443/x").as_deref(),
            Some("ai.example.com")
        );
        assert_eq!(n("[::1]:80").as_deref(), Some("[::1]"));
        assert_eq!(n("0:0:0:0:0:0:0:1").as_deref(), Some("[::1]"));
        assert_eq!(n("::"), None);
        assert_eq!(n("0.0.0.0"), None);
        assert_eq!(n("*.example.com"), None);
        assert_eq!(n(".example.com"), None);
        assert_eq!(n("  "), None);
        assert_eq!(n("a:b:c").as_deref(), Some("a:b:c"));
    }

    #[test]
    fn the_list_always_has_the_loopback_names() {
        let t = trusted(&[], "127.0.0.1", &[]);
        assert_eq!(t.names(), ["localhost", "127.0.0.1", "[::1]", "ai.local"]);
        assert!(!t.this_computer());
        let t = trusted(&["Dev.Example.com"], "0.0.0.0", &[]);
        assert!(t.this_computer());
        assert!(t.names().contains(&"dev.example.com".to_owned()));
    }

    #[test]
    fn hosts_match_by_exact_text_and_ignore_the_port() {
        let t = trusted(&[], "127.0.0.1", &[]);
        assert!(host_is_trusted("localhost:8081", &t));
        assert!(!host_is_trusted("LOCALHOST", &t));
        assert!(host_is_trusted("ai.local:1", &t));
        assert!(!host_is_trusted("evil.example", &t));
        assert!(!host_is_trusted("localhost:0", &t));
        assert!(!host_is_trusted("localhost:65536", &t));
        assert!(!host_is_trusted("localhost\n", &t));
        assert!(!host_is_trusted("", &t));
        assert!(host_is_trusted("[::1]:8081", &t));
        assert!(host_is_trusted("[0:0:0:0:0:0:0:1]", &t));
        assert!(!host_is_trusted("[::2]", &t));
    }

    #[test]
    fn card_addresses_count_only_on_a_wildcard_bind() {
        let list = [
            "192.168.1.5",
            "fe80::1%en0",
            "127.0.0.1",
            "169.254.1.1",
            "224.0.0.1",
            "::",
        ];
        let wild = trusted(&[], "0.0.0.0", &list);
        assert!(host_is_trusted("192.168.1.5:8081", &wild));
        assert!(host_is_trusted("[fe80::1]", &wild));
        assert!(!host_is_trusted("224.0.0.1", &wild));
        let tame = trusted(&[], "127.0.0.1", &list);
        assert!(!host_is_trusted("192.168.1.5", &tame));
        let on_this_computer = cards(&list);
        assert!(is_network_card_address(
            "192.168.1.5",
            on_this_computer.as_ref()
        ));
        assert!(is_network_card_address(
            "::ffff:192.168.1.5",
            on_this_computer.as_ref()
        ));
        assert!(!is_network_card_address(
            "127.0.0.1",
            on_this_computer.as_ref()
        ));
        assert!(!is_network_card_address(
            "10.9.9.9",
            on_this_computer.as_ref()
        ));
    }

    #[test]
    fn get_host_drops_port_80_and_falls_back_to_the_server() {
        let t = trusted(&[], "127.0.0.1", &[]);
        let host = |header: Option<&str>, server: (&str, u16)| get_host(header, server, &t);
        assert_eq!(
            host(Some("localhost:80"), ("127.0.0.1", 8081)).as_deref(),
            Ok("localhost")
        );
        assert_eq!(
            host(None, ("127.0.0.1", 8081)).as_deref(),
            Ok("127.0.0.1:8081")
        );
        assert_eq!(host(None, ("::1", 8081)).as_deref(), Ok("[::1]:8081"));
        assert_eq!(
            host(Some("evil.example:80"), ("127.0.0.1", 8081)),
            Err(UntrustedHost("evil.example".to_owned()))
        );
        assert_eq!(
            host(Some(""), ("127.0.0.1", 8081)),
            Err(UntrustedHost(String::new()))
        );
    }

    #[test]
    fn an_idna_refusal_stops_the_scan_at_that_entry() {
        let t = trusted(&["a..b", "later.example"], "127.0.0.1", &[]);
        // The loopback names come first, so they match before the bad entry is read.
        assert!(host_is_trusted("localhost", &t));
        assert!(!host_is_trusted("other.example", &t));
        // The entry after the bad one is never reached.
        assert!(!host_is_trusted("later.example", &t));
    }

    #[test]
    fn mdns_names_get_a_local_suffix() {
        assert_eq!(normalize_mdns_hostname("ai"), "ai.local");
        assert_eq!(normalize_mdns_hostname(" box.lan. "), "box.lan");
        assert_eq!(normalize_mdns_hostname(""), "ai.local");
        assert_eq!(normalize_mdns_hostname("."), ".local");
    }
}
