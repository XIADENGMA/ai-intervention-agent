//! The parts of Python's `ipaddress` that the network settings use: `ip_address`,
//! `ip_network(..., strict=False)` and their text.
//!
//! The standard library of Rust parses addresses too, but it accepts other text than Python and
//! prints it differently. A list entry that one side accepts and the other rejects would change
//! who may reach the server. So the parsing here follows CPython 3.13 step by step: octets of
//! one to three ASCII digits and no leading zero, hextets of one to four hex digits, one `::`,
//! an optional IPv4 tail, an IPv6 scope id after `%`, netmasks of IPv4 in dotted form or as a
//! host mask, and the IPv4-mapped IPv6 address printed with dots.

use std::fmt;

/// An IPv4 or IPv6 address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Address {
    V4(u32),
    V6 { bits: u128, scope: Option<String> },
}

/// A network: the address with the host bits cleared, and the prefix length.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Network {
    pub address: Address,
    pub prefix: u8,
}

fn parse_octet(text: &str) -> Option<u8> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) || text.len() > 3 {
        return None;
    }
    if text != "0" && text.starts_with('0') {
        return None;
    }
    text.parse::<u16>().ok().and_then(|n| u8::try_from(n).ok())
}

/// `IPv4Address(text)`.
fn parse_v4(text: &str) -> Option<u32> {
    if text.contains('/') || text.is_empty() {
        return None;
    }
    let octets: Vec<&str> = text.split('.').collect();
    if octets.len() != 4 {
        return None;
    }
    let mut value: u32 = 0;
    for octet in octets {
        value = value << 8 | u32::from(parse_octet(octet)?);
    }
    Some(value)
}

fn parse_hextet(text: &str) -> Option<u16> {
    if text.is_empty() || text.len() > 4 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u16::from_str_radix(text, 16).ok()
}

/// The 128 bits of an IPv6 address without scope id.
fn parse_v6_bits(text: &str) -> Option<u128> {
    if text.is_empty() {
        return None;
    }
    let mut parts: Vec<String> = text.split(':').map(str::to_owned).collect();
    if parts.len() < 3 {
        return None;
    }
    if parts.last().is_some_and(|last| last.contains('.')) {
        let tail = parse_v4(&parts.pop()?)?;
        parts.push(format!("{:x}", (tail >> 16) & 0xffff));
        parts.push(format!("{:x}", tail & 0xffff));
    }
    if parts.len() > 9 {
        return None;
    }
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
        let skipped = 8_i64 - (hi + lo) as i64;
        if skipped < 1 {
            return None;
        }
        (parts_hi, parts_lo, parts_skipped) = (hi, lo, skipped as usize);
    } else {
        if parts.len() != 8 || parts[0].is_empty() || parts[parts.len() - 1].is_empty() {
            return None;
        }
        (parts_hi, parts_lo, parts_skipped) = (parts.len(), 0, 0);
    }
    let mut value: u128 = 0;
    for part in &parts[..parts_hi] {
        value = value << 16 | u128::from(parse_hextet(part)?);
    }
    value = value.checked_shl(16 * parts_skipped as u32).unwrap_or(0);
    for part in &parts[parts.len() - parts_lo..] {
        value = value << 16 | u128::from(parse_hextet(part)?);
    }
    Some(value)
}

/// `IPv6Address(text)`: an address with an optional `%scope`.
fn parse_v6(text: &str) -> Option<(u128, Option<String>)> {
    if text.contains('/') {
        return None;
    }
    let (address, scope) = match text.split_once('%') {
        None => (text, None),
        Some((_, scope)) if scope.is_empty() || scope.contains('%') => return None,
        Some((address, scope)) => (address, Some(scope.to_owned())),
    };
    Some((parse_v6_bits(address)?, scope))
}

/// `ip_address(text)`. `None` is `ValueError`.
pub fn parse_address(text: &str) -> Option<Address> {
    if let Some(bits) = parse_v4(text) {
        return Some(Address::V4(bits));
    }
    parse_v6(text).map(|(bits, scope)| Address::V6 { bits, scope })
}

/// The digits of a prefix length, up to `max`.
fn prefix_from_string(text: &str, max: u32) -> Option<u8> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let digits = text.trim_start_matches('0');
    let value: u32 = if digits.is_empty() {
        0
    } else {
        digits.parse().ok()?
    };
    (value <= max).then_some(value as u8)
}

/// The prefix length of a 32-bit netmask, `1..10..0`. All ones and all zeros count.
fn prefix_from_mask_bits(bits: u32) -> Option<u8> {
    let trailing = bits.trailing_zeros().min(32);
    let prefix = 32 - trailing;
    let leading_ones = if trailing >= 32 { 0 } else { bits >> trailing };
    let all_ones = if prefix >= 32 {
        u32::MAX
    } else {
        (1_u32 << prefix) - 1
    };
    (leading_ones == all_ones).then_some(prefix as u8)
}

/// The prefix length that an IPv4 mask names: a number, a netmask or a host mask.
fn v4_prefix(text: &str) -> Option<u8> {
    if let Some(prefix) = prefix_from_string(text, 32) {
        return Some(prefix);
    }
    let bits = parse_v4(text)?;
    prefix_from_mask_bits(bits).or_else(|| prefix_from_mask_bits(!bits))
}

fn v4_netmask(prefix: u8) -> u32 {
    if prefix == 0 {
        0
    } else {
        u32::MAX << (32 - u32::from(prefix))
    }
}

fn v6_netmask(prefix: u8) -> u128 {
    if prefix == 0 {
        0
    } else {
        u128::MAX << (128 - u32::from(prefix))
    }
}

/// `ip_network(text, strict=False)`. Host bits are cleared. `None` is `ValueError`.
pub fn parse_network(text: &str) -> Option<Network> {
    let parts: Vec<&str> = text.split('/').collect();
    if parts.len() > 2 {
        return None;
    }
    let address = parts[0];
    let mask = parts.get(1).copied();
    if let Some(bits) = parse_v4(address) {
        let prefix = match mask {
            None => 32,
            Some(mask) => v4_prefix(mask)?,
        };
        return Some(Network {
            address: Address::V4(bits & v4_netmask(prefix)),
            prefix,
        });
    }
    let (bits, scope) = parse_v6(address)?;
    let prefix = match mask {
        None => 128,
        Some(mask) => prefix_from_string(mask, 128)?,
    };
    let masked = bits & v6_netmask(prefix);
    let scope = if masked == bits { scope } else { None };
    Some(Network {
        address: Address::V6 {
            bits: masked,
            scope,
        },
        prefix,
    })
}

impl Address {
    /// The IPv4 address inside an IPv4-mapped IPv6 address (`::ffff:a.b.c.d`).
    pub fn ipv4_mapped(&self) -> Option<u32> {
        match self {
            Self::V6 { bits, .. } if bits >> 32 == 0xffff => Some((bits & 0xffff_ffff) as u32),
            _ => None,
        }
    }
}

fn write_v4(f: &mut fmt::Formatter<'_>, bits: u32) -> fmt::Result {
    write!(
        f,
        "{}.{}.{}.{}",
        bits >> 24,
        (bits >> 16) & 0xff,
        (bits >> 8) & 0xff,
        bits & 0xff
    )
}

/// The compressed text of IPv6 bits: the first longest run of two or more zero hextets is `::`.
fn v6_text(bits: u128) -> String {
    let hextets: Vec<u16> = (0..8)
        .map(|index| ((bits >> (112 - 16 * index)) & 0xffff) as u16)
        .collect();
    let (mut best_start, mut best_len) = (0, 0);
    let (mut start, mut len) = (0, 0);
    for (index, hextet) in hextets.iter().enumerate() {
        if *hextet == 0 {
            if len == 0 {
                start = index;
            }
            len += 1;
            if len > best_len {
                best_len = len;
                best_start = start;
            }
        } else {
            len = 0;
        }
    }
    let render = |part: &[u16]| {
        part.iter()
            .map(|hextet| format!("{hextet:x}"))
            .collect::<Vec<_>>()
            .join(":")
    };
    if best_len > 1 {
        let head = render(&hextets[..best_start]);
        let tail = render(&hextets[best_start + best_len..]);
        format!("{head}::{tail}")
    } else {
        render(&hextets)
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::V4(bits) => write_v4(f, *bits),
            Self::V6 { bits, scope } => {
                if let Some(mapped) = self.ipv4_mapped() {
                    f.write_str("::ffff:")?;
                    write_v4(f, mapped)?;
                } else {
                    f.write_str(&v6_text(*bits))?;
                }
                match scope {
                    Some(scope) if !scope.is_empty() => write!(f, "%{scope}"),
                    _ => Ok(()),
                }
            }
        }
    }
}

impl fmt::Display for Network {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.address, self.prefix)
    }
}
