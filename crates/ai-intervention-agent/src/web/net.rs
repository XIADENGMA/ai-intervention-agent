//! Python's `ipaddress` rules for IP addresses and networks.
//!
//! The access list, the proxy rules and the token wall all read client addresses as text and
//! decide with `ipaddress`. Rust's `IpAddr` is stricter in some places and looser in others, so
//! the port keeps its own parser. It follows CPython 3.13: no leading zeros in an IPv4 octet, a
//! `%zone` suffix on an IPv6 address, a netmask or a hostmask after the `/` of an IPv4 network,
//! and the IPv4-mapped rules of `is_loopback`, `is_unspecified` and `is_multicast`. Tests replay
//! recorded Python output (`contract/vectors/web_net.json.gz`).

use std::fmt;

/// An address as `ipaddress.ip_address` holds it. An IPv6 address keeps its zone text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PyIp {
    V4(u32),
    V6 { ip: u128, scope: Option<String> },
}

/// A network as `ipaddress.ip_network(text, strict=False)` holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PyNetwork {
    network: PyIp,
    prefix: u8,
}

const V4_MAX_PREFIX: u8 = 32;
const V6_MAX_PREFIX: u8 = 128;
/// CPython refuses `int()` of more digits than this.
const INT_MAX_STR_DIGITS: usize = 4300;

impl PyIp {
    /// `ip_address(text)`. `None` is Python's `ValueError`.
    pub fn parse(text: &str) -> Option<PyIp> {
        Self::parse_v4(text).or_else(|| Self::parse_v6(text))
    }

    fn parse_v4(text: &str) -> Option<PyIp> {
        if text.contains('/') {
            return None;
        }
        v4_from_str(text).map(PyIp::V4)
    }

    fn parse_v6(text: &str) -> Option<PyIp> {
        if text.contains('/') {
            return None;
        }
        let (addr, scope) = match text.split_once('%') {
            None => (text, None),
            Some((_, zone)) if zone.is_empty() || zone.contains('%') => return None,
            Some((addr, zone)) => (addr, Some(zone.to_owned())),
        };
        v6_from_str(addr).map(|ip| PyIp::V6 { ip, scope })
    }

    pub fn is_v6(&self) -> bool {
        matches!(self, PyIp::V6 { .. })
    }

    /// `address.ipv4_mapped`: the IPv4 address inside `::ffff:a.b.c.d`.
    pub fn ipv4_mapped(&self) -> Option<PyIp> {
        match self {
            PyIp::V6 { ip, .. } if (ip >> 32) == 0xFFFF => {
                Some(PyIp::V4((ip & 0xFFFF_FFFF) as u32))
            }
            _ => None,
        }
    }

    /// `_normalize_addr`: an IPv4-mapped IPv6 address becomes the IPv4 address.
    pub fn unmapped(&self) -> PyIp {
        self.ipv4_mapped().unwrap_or_else(|| self.clone())
    }

    pub fn is_loopback(&self) -> bool {
        match self {
            PyIp::V4(ip) => (ip >> 24) == 127,
            PyIp::V6 { ip, .. } => match self.ipv4_mapped() {
                Some(v4) => v4.is_loopback(),
                None => *ip == 1,
            },
        }
    }

    pub fn is_unspecified(&self) -> bool {
        match self {
            PyIp::V4(ip) => *ip == 0,
            PyIp::V6 { ip, .. } => match self.ipv4_mapped() {
                Some(v4) => v4.is_unspecified(),
                None => *ip == 0,
            },
        }
    }

    pub fn is_multicast(&self) -> bool {
        match self {
            PyIp::V4(ip) => (ip >> 28) == 0xE,
            PyIp::V6 { ip, .. } => match self.ipv4_mapped() {
                Some(v4) => v4.is_multicast(),
                None => (ip >> 120) == 0xFF,
            },
        }
    }

    /// The address without its IPv6 zone.
    pub fn without_zone(&self) -> PyIp {
        match self {
            PyIp::V6 { ip, .. } => PyIp::V6 {
                ip: *ip,
                scope: None,
            },
            other => other.clone(),
        }
    }

    fn bits(&self) -> u128 {
        match self {
            PyIp::V4(ip) => u128::from(*ip),
            PyIp::V6 { ip, .. } => *ip,
        }
    }
}

/// `str(address)`. An IPv6 address prints compressed, with its zone.
impl fmt::Display for PyIp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PyIp::V4(ip) => write!(
                f,
                "{}.{}.{}.{}",
                ip >> 24,
                (ip >> 16) & 0xFF,
                (ip >> 8) & 0xFF,
                ip & 0xFF
            ),
            PyIp::V6 { ip, scope } => {
                // Python 3.13 writes an IPv4-mapped address with a dotted tail.
                match self.ipv4_mapped() {
                    Some(v4) => write!(f, "::ffff:{v4}")?,
                    None => f.write_str(&compress_hextets(*ip))?,
                }
                if let Some(zone) = scope {
                    write!(f, "%{zone}")?;
                }
                Ok(())
            }
        }
    }
}

impl PyNetwork {
    /// `ip_network(text, strict=False)`. `None` is Python's `ValueError`.
    pub fn parse(text: &str) -> Option<PyNetwork> {
        let pieces: Vec<&str> = text.split('/').collect();
        if pieces.len() > 2 {
            return None;
        }
        let (addr, mask) = (pieces[0], pieces.get(1).copied());
        Self::parse_v4(addr, mask).or_else(|| Self::parse_v6(addr, mask))
    }

    fn parse_v4(addr: &str, mask: Option<&str>) -> Option<PyNetwork> {
        let ip = v4_from_str(addr)?;
        let prefix = match mask {
            None => V4_MAX_PREFIX,
            Some(mask) => v4_prefix(mask)?,
        };
        let netmask = if prefix == 0 {
            0
        } else {
            u32::MAX << (32 - u32::from(prefix))
        };
        Some(PyNetwork {
            network: PyIp::V4(ip & netmask),
            prefix,
        })
    }

    fn parse_v6(addr: &str, mask: Option<&str>) -> Option<PyNetwork> {
        let PyIp::V6 { ip, scope } = PyIp::parse_v6(addr)? else {
            return None;
        };
        let prefix = match mask {
            None => V6_MAX_PREFIX,
            Some(mask) => prefix_from_digits(mask, V6_MAX_PREFIX)?,
        };
        let netmask = if prefix == 0 {
            0
        } else {
            u128::MAX << (128 - u32::from(prefix))
        };
        let masked = ip & netmask;
        // A network address with host bits set is rebuilt from the masked integer: no zone.
        let scope = if masked == ip { scope } else { None };
        Some(PyNetwork {
            network: PyIp::V6 { ip: masked, scope },
            prefix,
        })
    }

    pub fn prefix_len(&self) -> u8 {
        self.prefix
    }

    /// `address in network`. An IPv4 address is never in an IPv6 network, and the other way.
    pub fn contains(&self, address: &PyIp) -> bool {
        let width = match (&self.network, address) {
            (PyIp::V4(_), PyIp::V4(_)) => u32::from(V4_MAX_PREFIX),
            (PyIp::V6 { .. }, PyIp::V6 { .. }) => u32::from(V6_MAX_PREFIX),
            _ => return false,
        };
        if self.prefix == 0 {
            return true;
        }
        let host_bits = width - u32::from(self.prefix);
        address.bits() >> host_bits == self.network.bits() >> host_bits
    }
}

/// `str(network)`: the network address and the prefix length.
impl fmt::Display for PyNetwork {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.network, self.prefix)
    }
}

/// `_canonical_ip_entry`: one entry of an access list written the way the checks compare it.
///
/// A network becomes `str(ip_network(entry, strict=False))`. An address becomes `str(address)`,
/// with an IPv4-mapped IPv6 address written as IPv4. `None` is Python's `ValueError`.
pub fn canonical_ip_entry(entry: &str) -> Option<String> {
    if entry.contains('/') {
        return PyNetwork::parse(entry).map(|n| n.to_string());
    }
    PyIp::parse(entry).map(|ip| ip.unmapped().to_string())
}

fn v4_from_str(text: &str) -> Option<u32> {
    if text.is_empty() {
        return None;
    }
    let octets: Vec<&str> = text.split('.').collect();
    if octets.len() != 4 {
        return None;
    }
    let mut value = 0u32;
    for octet in octets {
        value = (value << 8) | parse_octet(octet)?;
    }
    Some(value)
}

fn parse_octet(octet: &str) -> Option<u32> {
    if octet.is_empty() || !octet.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if octet.len() > 3 {
        return None;
    }
    if octet != "0" && octet.starts_with('0') {
        return None;
    }
    let value: u32 = octet.parse().ok()?;
    (value <= 255).then_some(value)
}

fn parse_hextet(hextet: &str) -> Option<u128> {
    if !hextet.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    if hextet.len() > 4 {
        return None;
    }
    u128::from_str_radix(hextet, 16).ok()
}

fn v6_from_str(text: &str) -> Option<u128> {
    if text.is_empty() {
        return None;
    }
    let mut parts: Vec<String> = text.split(':').map(str::to_owned).collect();
    if parts.len() < 3 {
        return None;
    }
    if parts.last().is_some_and(|last| last.contains('.')) {
        let last = parts.pop()?;
        if last.contains('/') {
            return None;
        }
        let v4 = v4_from_str(&last)?;
        parts.push(format!("{:x}", (v4 >> 16) & 0xFFFF));
        parts.push(format!("{:x}", v4 & 0xFFFF));
    }
    // An IPv6 address has at most 8 colons.
    if parts.len() > 9 {
        return None;
    }
    // Disregarding the ends, find the `::` that stands for a run of zeros.
    let mut skip_index: Option<usize> = None;
    for (index, part) in parts.iter().enumerate().take(parts.len() - 1).skip(1) {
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
        if parts[parts.len() - 1].is_empty() {
            lo -= 1;
            if lo != 0 {
                return None;
            }
        }
        let skipped = 8_i64 - (hi as i64 + lo as i64);
        if skipped < 1 {
            return None;
        }
        (parts_hi, parts_lo, parts_skipped) = (hi, lo, skipped as u32);
    } else {
        if parts.len() != 8 {
            return None;
        }
        if parts[0].is_empty() || parts[parts.len() - 1].is_empty() {
            return None;
        }
        (parts_hi, parts_lo, parts_skipped) = (parts.len(), 0, 0);
    }
    let mut value: u128 = 0;
    for part in &parts[..parts_hi] {
        value = (value << 16) | parse_hextet(part)?;
    }
    value = value.checked_shl(16 * parts_skipped).unwrap_or(0);
    for part in &parts[parts.len() - parts_lo..] {
        value = (value << 16) | parse_hextet(part)?;
    }
    Some(value)
}

/// `_string_from_ip_int` of an IPv6 address: lower-case hextets, the first longest run of two or
/// more zero hextets written as `::`.
fn compress_hextets(ip: u128) -> String {
    let hextets: Vec<String> = (0..8)
        .map(|i| format!("{:x}", (ip >> (112 - 16 * i)) & 0xFFFF))
        .collect();
    let (mut best_start, mut best_len) = (usize::MAX, 0usize);
    let (mut start, mut len) = (usize::MAX, 0usize);
    for (index, hextet) in hextets.iter().enumerate() {
        if hextet == "0" {
            len += 1;
            if start == usize::MAX {
                start = index;
            }
            if len > best_len {
                best_len = len;
                best_start = start;
            }
        } else {
            len = 0;
            start = usize::MAX;
        }
    }
    if best_len <= 1 {
        return hextets.join(":");
    }
    let head = hextets[..best_start].join(":");
    let tail = hextets[best_start + best_len..].join(":");
    format!("{head}::{tail}")
}

/// The prefix length of an IPv4 network mask: digits, a netmask or a hostmask.
fn v4_prefix(mask: &str) -> Option<u8> {
    if let Some(prefix) = prefix_from_digits(mask, V4_MAX_PREFIX) {
        return Some(prefix);
    }
    let value = v4_from_str(mask)?;
    prefix_from_mask(value).or_else(|| prefix_from_mask(!value))
}

/// `_prefix_from_prefix_string`: ASCII digits only, no sign and no white space.
fn prefix_from_digits(text: &str, max: u8) -> Option<u8> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if text.len() > INT_MAX_STR_DIGITS {
        return None;
    }
    let significant = text.trim_start_matches('0');
    if significant.len() > 3 {
        return None;
    }
    let value: u32 = if significant.is_empty() {
        0
    } else {
        significant.parse().ok()?
    };
    u8::try_from(value).ok().filter(|v| *v <= max)
}

/// `_prefix_from_ip_int` for IPv4: ones then zeros, else no prefix. All ones and all zeros fit.
fn prefix_from_mask(mask: u32) -> Option<u8> {
    let trailing = if mask == 0 { 32 } else { mask.trailing_zeros() };
    let prefix = 32 - trailing;
    let leading_ones = u64::from(mask) >> trailing;
    let all_ones = (1u64 << prefix) - 1;
    (leading_ones == all_ones).then_some(prefix as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(text: &str) -> PyIp {
        PyIp::parse(text).unwrap_or_else(|| panic!("{text} should parse"))
    }

    #[test]
    fn ipv4_has_no_leading_zeros_and_exactly_four_octets() {
        assert!(PyIp::parse("10.0.0.1").is_some());
        assert!(PyIp::parse("010.0.0.1").is_none());
        assert!(PyIp::parse("10.0.0").is_none());
        assert!(PyIp::parse("10.0.0.256").is_none());
        assert!(PyIp::parse("10.0.0.1/8").is_none());
        assert!(PyIp::parse("١٠.0.0.1").is_none());
    }

    #[test]
    fn ipv6_compresses_like_python_and_keeps_the_zone() {
        assert_eq!(ip("0:0:0:0:0:0:0:1").to_string(), "::1");
        assert_eq!(ip("2001:db8:0:0:1:0:0:1").to_string(), "2001:db8::1:0:0:1");
        assert_eq!(ip("::ffff:127.0.0.1").to_string(), "::ffff:127.0.0.1");
        assert_eq!(ip("::ffff:7f00:1").to_string(), "::ffff:127.0.0.1");
        assert_eq!(ip("fe80::1%en0").to_string(), "fe80::1%en0");
        assert!(PyIp::parse("fe80::1%").is_none());
        assert!(PyIp::parse("fe80::1%a%b").is_none());
        assert!(PyIp::parse("1::2::3").is_none());
        assert!(PyIp::parse(":1:2:3:4:5:6:7").is_none());
    }

    #[test]
    fn mapped_addresses_follow_the_ipv4_rules() {
        let mapped = ip("::ffff:127.0.0.1");
        assert!(mapped.is_loopback());
        assert_eq!(mapped.unmapped().to_string(), "127.0.0.1");
        assert!(ip("::ffff:0.0.0.0").is_unspecified());
        assert!(ip("::ffff:224.0.0.1").is_multicast());
        assert!(!ip("::2").is_loopback());
    }

    #[test]
    fn networks_take_prefixes_netmasks_and_hostmasks() {
        let net = |t: &str| PyNetwork::parse(t).map(|n| n.to_string());
        assert_eq!(net("10.1.2.3/8").as_deref(), Some("10.0.0.0/8"));
        assert_eq!(net("10.1.2.3/255.0.0.0").as_deref(), Some("10.0.0.0/8"));
        assert_eq!(net("10.1.2.3/0.255.255.255").as_deref(), Some("10.0.0.0/8"));
        assert_eq!(net("10.1.2.3/0.0.0.0").as_deref(), Some("0.0.0.0/0"));
        assert_eq!(net("10.1.2.3").as_deref(), Some("10.1.2.3/32"));
        assert_eq!(net("10.1.2.3/08").as_deref(), Some("10.0.0.0/8"));
        assert_eq!(net("10.1.2.3/ 8"), None);
        assert_eq!(net("10.1.2.3/+8"), None);
        assert_eq!(net("10.1.2.3/33"), None);
        assert_eq!(net("10.1.2.3/1/2"), None);
        assert_eq!(net("::1/128").as_deref(), Some("::1/128"));
        assert_eq!(net("::1/255.255.0.0"), None);
        assert_eq!(net("fe80::1%en0/64").as_deref(), Some("fe80::/64"));
    }

    #[test]
    fn containment_never_crosses_versions() {
        let net = PyNetwork::parse("10.0.0.0/8").expect("network");
        assert!(net.contains(&ip("10.9.9.9")));
        assert!(!net.contains(&ip("11.0.0.1")));
        assert!(!net.contains(&ip("::ffff:10.0.0.1")));
        let all = PyNetwork::parse("::/0").expect("network");
        assert!(all.contains(&ip("2001:db8::1")));
        assert!(!all.contains(&ip("10.0.0.1")));
    }

    #[test]
    fn canonical_entries_unmap_addresses_and_mask_networks() {
        assert_eq!(
            canonical_ip_entry("::ffff:10.0.0.1").as_deref(),
            Some("10.0.0.1")
        );
        assert_eq!(
            canonical_ip_entry("10.0.0.5/8").as_deref(),
            Some("10.0.0.0/8")
        );
        assert_eq!(canonical_ip_entry("nope"), None);
    }
}
