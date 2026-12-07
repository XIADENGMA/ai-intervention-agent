//! The server-sent event bus, `GET /api/events` and the numbers behind
//! `GET /api/system/sse-stats`.
//!
//! This is the port of `_SSEBus`, `sse_events` and `sse_stats` of the Python server. A client sees
//! the same event names, ids, payload keys, replay, heartbeats and gap warnings.
//!
//! * [`bus`] holds the ring of events, the queues of the subscribers and the counters.
//! * [`forward`] turns the changes of the task queue into `task_changed` events.
//! * [`mod@format`] writes the text of payloads and frames.
//! * [`latency`] keeps the readings behind `latency_ms`.
//! * [`mode`] reads `AIIA_SSE_SCHEMA_VALIDATE`.
//! * [`stats`] is the snapshot that the stats route returns.
//! * [`stream`] is the body of the response.

pub mod bus;
pub mod format;
pub mod forward;
pub mod latency;
pub mod mode;
pub mod stats;
pub mod stream;

pub use bus::{Event, EventBus, Next, Subscription};
pub use mode::SchemaMode;
pub use stats::StatsSnapshot;

#[cfg(test)]
mod tests;
