//! The pure rules of the mDNS slice, ported from `web_ui_mdns_utils.py`.
//!
//! Three readers turn the `mdns.*` settings into decisions. A set of name rules tells a real
//! network card from a tunnel, a bridge or a system interface. [`detect_best_publish_ipv4`]
//! picks the one address that other devices on the local network can reach, or none. The
//! functions take a [`NetworkProbe`], so tests feed them scripted interface tables and routes.
//!
//! The settings readers take `serde_json::Value`, because Python pushes whatever the config
//! holds through `str()` and `bool()` and the answers for odd values are part of the behavior.

use std::collections::HashSet;
use std::net::Ipv4Addr;

use serde_json::Value;

use super::network::{Family, NetworkProbe};
use crate::pycompat;

pub const MDNS_DEFAULT_HOSTNAME: &str = "ai.local";
pub const MDNS_SERVICE_TYPE_HTTP: &str = "_http._tcp.local.";

/// How often `watch_network` looks at the network, in seconds.
pub const MDNS_WATCH_INTERVAL_SECONDS: f64 = 3.0;

/// A silence between two looks longer than this means the computer slept. The looks are
/// `MDNS_WATCH_INTERVAL_SECONDS` apart, so only a sleep makes a longer gap.
pub const MDNS_FROZEN_GAP_SECONDS: f64 = 15.0;

/// The least time between two refreshes. While the network flaps, refreshes are not busier.
pub const MDNS_MIN_REFRESH_SPACING_SECONDS: f64 = 10.0;

/// How long to wait before the first retry of a failed refresh. Each retry doubles it.
pub const MDNS_RETRY_FIRST_SECONDS: f64 = 10.0;

/// The longest wait between two retries. There is no cap on the number of retries.
pub const MDNS_RETRY_MAX_SECONDS: f64 = 600.0;

/// After this many failures in a row, each failure is only a debug line. Retries go on.
pub const MDNS_QUIET_AFTER_FAILURES: u32 = 6;

/// The result of one publish.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MdnsOutcome {
    /// The service is published.
    Published,
    /// It did not work this time, and it is worth another try later.
    Retry,
    /// There is nothing to do: mDNS is off, or the settings cannot work.
    Off,
}

impl MdnsOutcome {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Published => "published",
            Self::Retry => "retry",
            Self::Off => "off",
        }
    }
}

/// What the service is doing about publishing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MdnsPhase {
    /// Published and standing.
    Published,
    /// Tried and failed, and another try is due.
    Failed,
    /// Never published anything, nothing to retry.
    Idle,
}

impl MdnsPhase {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Published => "published",
            Self::Failed => "failed",
            Self::Idle => "idle",
        }
    }
}

const ON_WORDS: [&str; 5] = ["true", "1", "yes", "on", "enabled"];
const OFF_WORDS: [&str; 5] = ["false", "0", "no", "off", "disabled"];
const LOOPBACK_BIND_HOSTS: [&str; 4] = ["127.0.0.1", "localhost", "::1", "[::1]"];

/// Prefixes of the bridges and virtual switches of containers and virtual machines: Linux,
/// then macOS, then Windows. The addresses of these cards work between the computer and its
/// guests, and a phone on the local network cannot reach them.
const BRIDGE_NAME_PREFIXES: [&str; 20] = [
    "docker",
    "br-",
    "veth",
    "virbr",
    "vmnet",
    "cni",
    "flannel",
    "lxcbr",
    "lxdbr",
    "incusbr",
    "podman",
    "vboxnet",
    "cali",
    "kube",
    "bridge",
    "vmenet",
    "vnic",
    "vethernet",
    "vmware",
    "virtualbox",
];

/// Words that mark a tunnel (a VPN, the TUN mode of a proxy) when they are part of the name.
const TUNNEL_NAME_TOKENS: [&str; 8] = [
    "tun",
    "tap",
    "wg",
    "tailscale",
    "zerotier",
    "vpn",
    "ppp",
    "ipsec",
];

/// Interfaces that macOS makes for itself: AirDrop, low latency Wi-Fi, the personal hotspot,
/// tunnel placeholders. None of them reaches the local network.
const MACOS_SYSTEM_PREFIXES: [&str; 8] =
    ["awdl", "llw", "anpi", "ap", "gif", "stf", "pdp_ip", "xhc"];

const PRIMARY_NAME_PREFIXES: [&str; 6] = ["en", "eth", "wlan", "wl", "wi-fi", "wifi"];

/// `str(value).strip().lower()` for the values that can equal one of the words. A list or an
/// object prints as `[...]` or `{...}` and never matches, so it gives `None`.
fn word_of(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(pycompat::strip(text).to_lowercase()),
        Value::Number(number) => Some(number.to_string()),
        Value::Null => Some("none".to_owned()),
        Value::Bool(_) | Value::Array(_) | Value::Object(_) => None,
    }
}

/// Whether `mdns.enabled` asks for mDNS.
///
/// A bool is taken as it is. Text is read without regard to case: `true`, `1`, `yes`, `on` and
/// `enabled` mean on, `false`, `0`, `no`, `off` and `disabled` mean off. Everything else,
/// including `"auto"` and a missing value, follows the listen address `host`: on unless it is a
/// loopback address.
pub fn mdns_enabled(value: &Value, host: &str) -> bool {
    if let Value::Bool(flag) = value {
        return *flag;
    }
    if let Some(word) = word_of(value) {
        if ON_WORDS.contains(&word.as_str()) {
            return true;
        }
        if OFF_WORDS.contains(&word.as_str()) {
            return false;
        }
    }
    let host = pycompat::strip(host).to_lowercase();
    !LOOPBACK_BIND_HOSTS.contains(&host.as_str())
}

/// The host name to publish, from `mdns.hostname`. Anything but non-empty text gives the
/// default. One trailing dot is dropped, and a name without a dot gets `.local`.
pub fn normalize_mdns_hostname(value: &Value) -> String {
    let Value::String(text) = value else {
        return MDNS_DEFAULT_HOSTNAME.to_owned();
    };
    let hostname = pycompat::strip(text);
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

/// Whether `mdns.auto_refresh` asks to publish again after the network changes. Only an
/// explicit false turns it off: a bool, or one of the off words as text. A missing value and
/// any other value mean on.
pub fn mdns_auto_refresh(value: &Value) -> bool {
    if let Value::Bool(flag) = value {
        return *flag;
    }
    word_of(value).is_none_or(|word| !OFF_WORDS.contains(&word.as_str()))
}

/// `re.match(r"^(p1|p2|...)\d*$", name)`: a prefix and then any number of digits. Python's `$`
/// also matches before one newline at the end, and `\d` is any Unicode decimal digit.
fn is_prefix_and_digits(name: &str, prefixes: &[&str]) -> bool {
    let body = name.strip_suffix('\n').unwrap_or(name);
    prefixes.iter().any(|prefix| {
        body.strip_prefix(prefix)
            .is_some_and(|rest| rest.chars().all(|c| pycompat::decimal_digit(c).is_some()))
    })
}

/// A card whose address never belongs to the local network: loopback, a tunnel, a system
/// interface of macOS.
pub fn is_tunnel_or_system_interface(ifname: &str) -> bool {
    let name = ifname.to_lowercase();
    is_prefix_and_digits(&name, &["lo"])
        || is_prefix_and_digits(&name, &MACOS_SYSTEM_PREFIXES)
        || TUNNEL_NAME_TOKENS.iter().any(|token| name.contains(token))
}

/// A card that is probably not a real wired or wireless card: a tunnel, a system interface, or
/// the bridge of a container or a virtual machine. A guess from the name.
pub fn is_probably_virtual_interface(ifname: &str) -> bool {
    let name = ifname.to_lowercase();
    is_tunnel_or_system_interface(&name)
        || BRIDGE_NAME_PREFIXES
            .iter()
            .any(|prefix| name.starts_with(prefix))
}

/// A name that looks like a real wired or wireless card: `en0`, `eth0`, `wlan0`, `Wi-Fi`.
pub fn is_primary_interface(ifname: &str) -> bool {
    let name = ifname.to_lowercase();
    PRIMARY_NAME_PREFIXES
        .iter()
        .any(|prefix| name.starts_with(prefix))
}

/// What Python's `ipaddress.ip_address` accepts as an IPv4 address: four decimal parts, one to
/// three digits each, no leading zero, no sign, no space. Python reads IPv6 text and rubbish
/// as "not IPv4" in every place that matters here, and so does `None`.
pub fn parse_ipv4(text: &str) -> Option<Ipv4Addr> {
    let mut octets = [0u8; 4];
    let mut parts = text.split('.');
    for slot in &mut octets {
        let part = parts.next()?;
        if part.is_empty() || part.len() > 3 || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        if part.len() > 1 && part.starts_with('0') {
            return None;
        }
        *slot = part.parse().ok()?;
    }
    if parts.next().is_some() {
        return None;
    }
    Some(Ipv4Addr::from(octets))
}

fn in_network(ip: Ipv4Addr, network: u32, prefix: u32) -> bool {
    let mask = if prefix == 0 {
        0
    } else {
        u32::MAX << (32 - prefix)
    };
    u32::from(ip) & mask == network
}

/// The blocks that the IANA special registry lists as not globally reachable, as Python 3.13
/// has them. The older lists differ for `192.0.0.0/24` only.
const PRIVATE_NETWORKS: [(u32, u32); 14] = [
    (0x0000_0000, 8),
    (0x0a00_0000, 8),
    (0x7f00_0000, 8),
    (0xa9fe_0000, 16),
    (0xac10_0000, 12),
    (0xc000_0000, 24),
    (0xc000_00aa, 31),
    (0xc000_0200, 24),
    (0xc0a8_0000, 16),
    (0xc612_0000, 15),
    (0xc633_6400, 24),
    (0xcb00_7100, 24),
    (0xf000_0000, 4),
    (0xffff_ffff, 32),
];

/// `192.0.0.9` and `192.0.0.10` are inside `192.0.0.0/24` and still globally reachable.
const PRIVATE_EXCEPTIONS: [u32; 2] = [0xc000_0009, 0xc000_000a];

/// `IPv4Address.is_private` of Python 3.13.
fn is_private(ip: Ipv4Addr) -> bool {
    PRIVATE_NETWORKS
        .iter()
        .any(|&(network, prefix)| in_network(ip, network, prefix))
        && !PRIVATE_EXCEPTIONS.contains(&u32::from(ip))
}

/// `198.18.0.0/15`, which proxy software uses for its TUN mode and its fake addresses. Devices
/// on the local network cannot reach it.
fn in_fake_ip_network(ip: Ipv4Addr) -> bool {
    in_network(ip, 0xc612_0000, 15)
}

/// The address of the default route, or `None` when there is no route or the address cannot
/// be a local network address (loopback, link local, unspecified, not IPv4).
pub fn default_route_ipv4(probe: &dyn NetworkProbe) -> Option<String> {
    let text = probe.route_source()?;
    let ip = parse_ipv4(&text)?;
    if ip.is_loopback() || ip.is_link_local() || ip.is_unspecified() {
        return None;
    }
    Some(text)
}

/// The enabled, non-loopback IPv4 addresses of this computer, in a fixed order: private
/// addresses first, then cards that look real, then by card name, then by address.
///
/// With `prefer_physical`, the addresses of bridges, virtual switches, tunnels and system
/// interfaces are left out. Without it, bridges and virtual switches stay in. Addresses in
/// `198.18.0.0/15` are always left out. The order does not depend on the order in which the
/// system lists the cards. A card list that cannot be read gives an empty list.
pub fn list_non_loopback_ipv4(probe: &dyn NetworkProbe, prefer_physical: bool) -> Vec<String> {
    let Ok(cards) = probe.cards() else {
        return Vec::new();
    };
    let mut found: Vec<((u8, u8), &str, &str)> = Vec::new();
    for card in &cards {
        let skip = if prefer_physical {
            is_probably_virtual_interface(&card.name)
        } else {
            is_tunnel_or_system_interface(&card.name)
        };
        if skip || card.up == Some(false) {
            continue;
        }
        let primary = u8::from(!is_primary_interface(&card.name));
        for entry in &card.addresses {
            if entry.family != Family::V4 {
                continue;
            }
            let Some(ip) = parse_ipv4(&entry.address) else {
                continue;
            };
            if ip.is_loopback() || ip.is_link_local() || ip.is_unspecified() {
                continue;
            }
            if in_fake_ip_network(ip) {
                continue;
            }
            found.push((
                (u8::from(!is_private(ip)), primary),
                &card.name,
                &entry.address,
            ));
        }
    }
    found.sort_by(|a, b| (a.0, a.1, a.2).cmp(&(b.0, b.1, b.2)));
    let mut seen = HashSet::new();
    found
        .into_iter()
        .filter(|(_, _, address)| seen.insert(*address))
        .map(|(_, _, address)| address.to_owned())
        .collect()
}

/// Whether the card list can be read at all.
fn nic_listing_works(probe: &dyn NetworkProbe) -> bool {
    probe.cards().is_ok()
}

/// The IPv4 address to publish: one that other devices on the local network can reach.
///
/// A listen address that is a usable IPv4 address is taken as it is. Otherwise the choice is
/// among the addresses of the real cards: the one of the default route first, else the first of
/// the list. With no real card address the answer is `None`. A default route address is not
/// made up to fill the gap, because on a computer with a proxy in TUN mode that address is the
/// tunnel, and publishing it points `ai.local` at an address nobody can reach.
///
/// Two exceptions. When the default route runs over a bridge or a virtual switch (the network
/// card of Hyper-V is one), that address is used. When the card list cannot be read, the route
/// is the only clue and it is used too.
pub fn detect_best_publish_ipv4(bind_interface: &str, probe: &dyn NetworkProbe) -> Option<String> {
    if let Some(bind) = parse_ipv4(bind_interface)
        && !bind.is_loopback()
        && !bind.is_unspecified()
        && !bind.is_link_local()
    {
        return Some(bind_interface.to_owned());
    }

    let candidates = list_non_loopback_ipv4(probe, true);
    let route_ip = default_route_ipv4(probe);
    if let Some(route) = &route_ip
        && candidates.contains(route)
    {
        return route_ip;
    }
    if let Some(first) = candidates.first() {
        return Some(first.clone());
    }

    let others = list_non_loopback_ipv4(probe, false);
    if let Some(route) = &route_ip {
        if others.contains(route) {
            return route_ip;
        }
        if others.is_empty() && !nic_listing_works(probe) {
            return route_ip;
        }
    }
    None
}

/// The IPv4 addresses of the real cards that are up, sorted as text.
pub fn network_addresses(probe: &dyn NetworkProbe) -> Vec<String> {
    let mut addresses = list_non_loopback_ipv4(probe, true);
    addresses.sort();
    addresses
}

/// The network as far as mDNS cares. Two equal snapshots mean the network did not change.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NetworkSnapshot {
    /// The address that would be published, or `None` when there is none.
    pub publish_ip: Option<String>,
    /// All the addresses of the real cards, sorted. A card more or a card less means the
    /// responder must be built again.
    pub addresses: Vec<String>,
}

impl NetworkSnapshot {
    /// The network now, for a service that listens on `bind_interface`.
    pub fn take(bind_interface: &str, probe: &dyn NetworkProbe) -> Self {
        let addresses = network_addresses(probe);
        Self {
            publish_ip: detect_best_publish_ipv4(bind_interface, probe),
            addresses,
        }
    }
}
