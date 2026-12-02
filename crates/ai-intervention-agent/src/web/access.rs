//! Who may connect, and which address a request counts under.
//!
//! This is `web_ui_security.py` (the access list `_is_ip_allowed`, `X-Forwarded-For` and the proxy
//! hops, the proxy HTTPS rule) and the address rules of `web_ui_auth.py`. The rules read client
//! addresses as text, because the client identity can be junk when access control is off, and a
//! junk identity must still name a rate-limit bucket.

use crate::config::NetworkSecurityConfig;
use crate::pycompat;

use super::net::{PyIp, PyNetwork, canonical_ip_entry};

/// `network_security.trusted_proxy_hops` when the file does not say, or says something unusable.
pub const DEFAULT_TRUSTED_PROXY_HOPS: u8 = 1;
/// The most proxies in front of the Web UI that the settings accept.
pub const MAX_TRUSTED_PROXY_HOPS: i64 = 8;
/// What the access list falls back to: this computer only.
pub const LOOPBACK_ALLOWED_NETWORKS: [&str; 2] = ["127.0.0.0/8", "::1/128"];

/// `validate_trusted_proxy_hops`: a whole number from 0 to 8, else 1.
pub fn validate_trusted_proxy_hops(value: i64) -> u8 {
    match u8::try_from(value) {
        Ok(hops) if i64::from(hops) <= MAX_TRUSTED_PROXY_HOPS => hops,
        _ => DEFAULT_TRUSTED_PROXY_HOPS,
    }
}

/// One entry of an access list, parsed once.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Entry {
    Network(PyNetwork),
    Address(PyIp),
}

impl Entry {
    fn parse(canonical: &str) -> Option<Entry> {
        if canonical.contains('/') {
            PyNetwork::parse(canonical).map(Entry::Network)
        } else {
            PyIp::parse(canonical).map(|ip| Entry::Address(ip.unmapped()))
        }
    }

    fn matches(&self, client: &PyIp) -> bool {
        match self {
            Entry::Network(network) => network.contains(client),
            Entry::Address(address) => address == client,
        }
    }
}

/// `normalize_ip_entries`: trimmed, valid, canonical and without repeats, in the order given.
/// Empty entries and entries that are no address or network are dropped.
pub fn normalize_ip_entries(items: &[String]) -> Vec<String> {
    let mut valid: Vec<String> = Vec::new();
    for item in items {
        let text = pycompat::strip(item);
        if text.is_empty() {
            continue;
        }
        let Some(canonical) = canonical_ip_entry(text) else {
            continue;
        };
        if !valid.contains(&canonical) {
            valid.push(canonical);
        }
    }
    valid
}

/// `validate_allowed_networks` for a list: nothing usable means this computer only.
pub fn validate_allowed_networks(items: &[String]) -> Vec<String> {
    let valid = normalize_ip_entries(items);
    if valid.is_empty() {
        return LOOPBACK_ALLOWED_NETWORKS.map(String::from).to_vec();
    }
    valid
}

/// The `network_security` section as the access checks read it, validated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessPolicy {
    access_control_enabled: bool,
    allowed: Vec<Entry>,
    blocked: Vec<Entry>,
    proxy_hops: u8,
}

impl AccessPolicy {
    /// `validate_network_security_config`, then the lists parsed.
    pub fn from_config(section: &NetworkSecurityConfig) -> Self {
        let parse_all = |items: Vec<String>| -> Vec<Entry> {
            items.iter().filter_map(|e| Entry::parse(e)).collect()
        };
        Self {
            access_control_enabled: section.access_control_enabled,
            allowed: parse_all(validate_allowed_networks(&section.allowed_networks)),
            blocked: parse_all(normalize_ip_entries(&section.blocked_ips)),
            proxy_hops: validate_trusted_proxy_hops(section.trusted_proxy_hops),
        }
    }

    pub fn trusted_proxy_hops(&self) -> u8 {
        self.proxy_hops
    }

    /// `_is_ip_allowed`: blocked beats allowed, and an address that is no address is refused.
    /// With access control off everything passes, even junk.
    pub fn is_ip_allowed(&self, client_ip: &str) -> bool {
        if !self.access_control_enabled {
            return true;
        }
        let Some(client) = PyIp::parse(client_ip).map(|ip| ip.unmapped()) else {
            return false;
        };
        if self.blocked.iter().any(|entry| entry.matches(&client)) {
            return false;
        }
        self.allowed.iter().any(|entry| entry.matches(&client))
    }
}

/// `_parse_forwarded_for`: the client that `hops` proxies agree on, the `hops`-th entry from the
/// right. Each proxy appends its peer on the right, so the left side is the visitor's own claim.
/// A list shorter than `hops` gives its first entry. Zero hops means the header is not trusted.
pub fn parse_forwarded_for(forwarded_for: &str, hops: u8) -> String {
    if hops < 1 || forwarded_for.is_empty() {
        return String::new();
    }
    let parts = rsplit_hops(forwarded_for, hops);
    pycompat::strip(parts[parts.len().saturating_sub(usize::from(hops))]).to_owned()
}

/// Python's `text.rsplit(",", hops)`: at most `hops` cuts from the right, pieces in order.
fn rsplit_hops(text: &str, hops: u8) -> Vec<&str> {
    let mut pieces: Vec<&str> = text.rsplitn(usize::from(hops) + 1, ',').collect();
    pieces.reverse();
    pieces
}

/// `_should_trust_forwarded_for`: only a proxy on this computer may tell who the visitor is.
pub fn should_trust_forwarded_for(remote_addr: &str) -> bool {
    if remote_addr.is_empty() {
        return false;
    }
    PyIp::parse(remote_addr).is_some_and(|ip| ip.unmapped().is_loopback())
}

/// `_get_request_client_ip`: the connection address, or the visitor that a local proxy names.
pub fn request_client_ip(remote_addr: &str, forwarded_for: &str, hops: u8) -> String {
    let remote = pycompat::strip(remote_addr);
    if should_trust_forwarded_for(remote) && hops > 0 {
        let forwarded = parse_forwarded_for(pycompat::strip(forwarded_for), hops);
        if !forwarded.is_empty() {
            return forwarded;
        }
    }
    remote.to_owned()
}

/// `_proxy_says_https`: did a proxy on this computer say that the visitor used HTTPS?
pub fn proxy_says_https(connection_ip: &str, hops: u8, forwarded_proto: &str) -> bool {
    if !should_trust_forwarded_for(connection_ip) || hops < 1 {
        return false;
    }
    let entries = rsplit_hops(forwarded_proto, hops);
    pycompat::strip(entries[entries.len().saturating_sub(usize::from(hops))]).to_lowercase()
        == "https"
}

/// `_proxy_hides_the_visitor`: a request from a proxy on this computer that carries proxy headers
/// but no usable `X-Forwarded-For`. The connection address is then the proxy's own.
pub fn proxy_hides_the_visitor(
    connection_ip: &str,
    hops: u8,
    carries_forwarding_headers: bool,
    forwarded_for: &str,
) -> bool {
    if !should_trust_forwarded_for(connection_ip) {
        return false;
    }
    if hops < 1 || !carries_forwarding_headers {
        return false;
    }
    parse_forwarded_for(pycompat::strip(forwarded_for), hops).is_empty()
}

/// `carries_forwarding_headers`: does one name show that a reverse proxy passed the request on?
pub fn carries_forwarding_headers<'a>(names: impl IntoIterator<Item = &'a str>) -> bool {
    names.into_iter().any(|name| {
        let lowered = pycompat::strip(name).to_lowercase();
        lowered == "forwarded" || lowered == "x-real-ip" || lowered.starts_with("x-forwarded-")
    })
}

/// `is_loopback_address`: `127.0.0.0/8`, `::1`, an IPv4-mapped loopback address or `localhost`.
/// Anything that is no address is not on this computer.
pub fn is_loopback_address(value: &str) -> bool {
    let text = pycompat::strip(value).to_lowercase();
    if text == "localhost" {
        return true;
    }
    PyIp::parse(&text).is_some_and(|ip| ip.unmapped().is_loopback())
}

fn bind_host_text(host: &str) -> &str {
    pycompat::strip(host).trim_matches(['[', ']'])
}

/// `bind_host_is_loopback`: does a Web UI that listens on `host` accept this computer only?
pub fn bind_host_is_loopback(host: &str) -> bool {
    is_loopback_address(bind_host_text(host))
}

/// `bind_host_is_wildcard`: does it listen on every address (`0.0.0.0`, `::`)?
pub fn bind_host_is_wildcard(host: &str) -> bool {
    let text = bind_host_text(host);
    if text.is_empty() {
        return true;
    }
    PyIp::parse(text).is_some_and(|ip| ip.is_unspecified())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(allowed: &[&str], blocked: &[&str], enabled: bool) -> AccessPolicy {
        AccessPolicy::from_config(&NetworkSecurityConfig {
            allowed_networks: allowed.iter().map(|s| (*s).to_owned()).collect(),
            blocked_ips: blocked.iter().map(|s| (*s).to_owned()).collect(),
            access_control_enabled: enabled,
            ..NetworkSecurityConfig::default()
        })
    }

    #[test]
    fn forwarded_for_counts_from_the_right() {
        assert_eq!(
            parse_forwarded_for("1.1.1.1, 2.2.2.2, 3.3.3.3", 1),
            "3.3.3.3"
        );
        assert_eq!(
            parse_forwarded_for("1.1.1.1, 2.2.2.2, 3.3.3.3", 2),
            "2.2.2.2"
        );
        assert_eq!(parse_forwarded_for("1.1.1.1, 2.2.2.2", 5), "1.1.1.1");
        assert_eq!(parse_forwarded_for("1.1.1.1", 0), "");
        assert_eq!(parse_forwarded_for("", 1), "");
    }

    #[test]
    fn only_a_local_proxy_names_the_visitor() {
        assert_eq!(request_client_ip("127.0.0.1", "9.9.9.9", 1), "9.9.9.9");
        assert_eq!(request_client_ip("127.0.0.1", "9.9.9.9", 0), "127.0.0.1");
        assert_eq!(request_client_ip("10.0.0.7", "9.9.9.9", 1), "10.0.0.7");
        assert_eq!(
            request_client_ip("::ffff:127.0.0.1", "9.9.9.9", 1),
            "9.9.9.9"
        );
        assert_eq!(request_client_ip("127.0.0.1", "  ", 1), "127.0.0.1");
    }

    #[test]
    fn blocked_beats_allowed_and_junk_is_refused() {
        let p = policy(&["10.0.0.0/8"], &["10.0.0.5"], true);
        assert!(p.is_ip_allowed("10.1.2.3"));
        assert!(!p.is_ip_allowed("10.0.0.5"));
        assert!(!p.is_ip_allowed("::ffff:10.0.0.5"));
        assert!(!p.is_ip_allowed("11.0.0.1"));
        assert!(!p.is_ip_allowed("not an address"));
        assert!(policy(&[], &[], false).is_ip_allowed("not an address"));
        // Nothing usable in the allowed list means this computer only.
        let p = policy(&["nope"], &[], true);
        assert!(p.is_ip_allowed("127.0.0.9"));
        assert!(!p.is_ip_allowed("10.0.0.1"));
    }

    #[test]
    fn hops_outside_zero_to_eight_fall_back_to_one() {
        assert_eq!(validate_trusted_proxy_hops(0), 0);
        assert_eq!(validate_trusted_proxy_hops(8), 8);
        assert_eq!(validate_trusted_proxy_hops(9), 1);
        assert_eq!(validate_trusted_proxy_hops(-1), 1);
    }

    #[test]
    fn bind_hosts_are_read_like_the_wall_reads_them() {
        assert!(bind_host_is_loopback("127.0.0.1"));
        assert!(bind_host_is_loopback("[::1]"));
        assert!(bind_host_is_loopback(" LOCALHOST "));
        assert!(!bind_host_is_loopback("0.0.0.0"));
        assert!(!bind_host_is_loopback("192.168.1.5"));
        assert!(bind_host_is_wildcard("0.0.0.0"));
        assert!(bind_host_is_wildcard("[::]"));
        assert!(bind_host_is_wildcard(""));
        assert!(!bind_host_is_wildcard("192.168.1.5"));
    }

    #[test]
    fn proxy_headers_are_found_by_name() {
        assert!(carries_forwarding_headers(["host", "X-Forwarded-Proto"]));
        assert!(carries_forwarding_headers(["forwarded"]));
        assert!(carries_forwarding_headers(["x-real-ip"]));
        assert!(!carries_forwarding_headers(["host", "accept"]));
    }
}
