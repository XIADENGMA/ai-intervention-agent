//! The 2026-07-28 era of the protocol.
//!
//! The Python SDK serves two protocol eras on one pipe. The first request of a connection
//! decides which one it is. The handshake era starts with `initialize`. The 2026-07-28 era has
//! no handshake: each request names the protocol version in `params._meta`, and
//! `server/discover` describes the server. This module holds what is specific to that era: the
//! decision of the era from the first frames, how to tell a request of the era, the check of its
//! envelope and params with the error text of the SDK, and the shape of its answers. The
//! connection logic that uses them lives in `rpc/era.rs`.

pub mod envelope;
pub mod era;
pub mod params;
pub mod schema;
pub mod shape;
