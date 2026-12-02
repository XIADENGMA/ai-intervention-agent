//! The network cards of this computer and the route to the internet, behind a trait.
//!
//! Python reads the cards with `psutil` and finds the route with a UDP socket that never sends.
//! The trait lets a test script both. [`SystemNetwork`] is the real reader: `if-addrs` for the
//! cards and the same connect-without-sending trick for the route.

use std::net::{IpAddr, Ipv4Addr, UdpSocket};

use thiserror::Error;

/// The family of one card address, like `snicaddr.family` of `psutil`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    V4,
    V6,
    /// Anything else the system lists, such as the hardware address of a card.
    Other,
}

/// One address of a card. The text is kept as the system gave it, because the rules that read
/// it (strict dotted quads, the sort order) work on the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardAddress {
    pub family: Family,
    pub address: String,
}

/// One network card, like one entry of `psutil.net_if_addrs()` joined with `net_if_stats()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    pub name: String,
    /// `None` when the system has no state for the card. Python counts that as up.
    pub up: Option<bool>,
    pub addresses: Vec<CardAddress>,
}

/// The card list could not be read.
#[derive(Debug, Error)]
#[error("{0}")]
pub struct ProbeError(pub String);

/// What the rules need to know about the network.
///
/// Nothing may be kept between two calls. The answer changes with a Wi-Fi switch or a cable,
/// and the watcher exists to notice that.
pub trait NetworkProbe: Send + Sync {
    /// The cards with their addresses, in the order the system lists them.
    fn cards(&self) -> Result<Vec<Card>, ProbeError>;

    /// The IPv4 address that the system would send from to reach a public host, as text, or
    /// `None` when there is no route. Nothing is sent. The caller decides whether the address
    /// is usable.
    fn route_source(&self) -> Option<String>;
}

/// The real network of this computer.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemNetwork;

impl NetworkProbe for SystemNetwork {
    fn cards(&self) -> Result<Vec<Card>, ProbeError> {
        let interfaces = if_addrs::get_if_addrs().map_err(|error| ProbeError(error.to_string()))?;
        let mut cards: Vec<Card> = Vec::new();
        for interface in interfaces {
            let entry = match interface.ip() {
                IpAddr::V4(ip) => CardAddress {
                    family: Family::V4,
                    address: ip.to_string(),
                },
                IpAddr::V6(ip) => CardAddress {
                    family: Family::V6,
                    address: ip.to_string(),
                },
            };
            // `psutil` groups the addresses of one card, and `isup` is true when the card runs.
            // `if-addrs` reports IFF_RUNNING on Unix and the operational status on Windows.
            match cards.iter_mut().find(|card| card.name == interface.name) {
                Some(card) => card.addresses.push(entry),
                None => cards.push(Card {
                    up: Some(interface.is_oper_up()),
                    name: interface.name,
                    addresses: vec![entry],
                }),
            }
        }
        Ok(cards)
    }

    fn route_source(&self) -> Option<String> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
        socket.connect((Ipv4Addr::new(8, 8, 8, 8), 80)).ok()?;
        Some(socket.local_addr().ok()?.ip().to_string())
    }
}
