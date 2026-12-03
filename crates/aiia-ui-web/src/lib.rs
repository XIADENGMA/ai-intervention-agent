//! Typed wrappers over `web-sys`: DOM helpers, element handles, listeners, timers, storage, fetch,
//! clipboard, focus, page visibility, size observer, number format, clocks, `EventSource` and
//! `BroadcastChannel`.
//!
//! The `web-sys` feature list lives in this crate's `Cargo.toml` and nowhere else.
//!
//! Every listener, timer and stream is a guard that undoes itself on drop, so the page leaks no
//! closure and a teardown is one drop. The browser is reached through traits where a test
//! needs a stand-in: [`storage::Store`], [`clock::Clock`], [`timers::Scheduler`], [`http::Http`],
//! [`spawn::Spawner`]. Each trait has a double that runs on the host.
//!
//! A call into `web-sys` panics when the code runs on the host, because there is no browser
//! behind it. Tests on the host therefore use the doubles and never the `Web*` types.

pub mod audio;
pub mod channel;
pub mod clipboard;
pub mod clipboard_read;
pub mod clock;
pub mod dom;
pub mod els;
pub mod env;
mod error;
pub mod events;
pub mod focus;
pub mod http;
pub mod notify;
pub mod number_format;
pub mod plural_rules;
pub mod resize_watch;
pub mod spawn;
pub mod sse;
pub mod storage;
pub mod timers;
pub mod visibility;

pub use error::WebError;
