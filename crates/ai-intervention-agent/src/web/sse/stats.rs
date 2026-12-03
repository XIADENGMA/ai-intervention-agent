//! The numbers of the bus: `SSEBusStatsSnapshot`.

use indexmap::IndexMap;
use serde_json::{Map, Value, json};

use super::latency::Latency;
use super::mode::SchemaMode;

/// What `stats_snapshot()` returns. Every count only grows, except `subscriber_count` and
/// `history_size`, which are what the bus holds now.
#[derive(Debug, Clone, PartialEq)]
pub struct StatsSnapshot {
    /// Calls of `emit`, including those that were replaced by an `oversize_drop` notice.
    pub emit_total: u64,
    /// The id that the last `emit` was given. Ids start at 1, so 0 means that nothing was emitted.
    pub latest_event_id: u64,
    /// Subscriptions that asked for an id that the history no longer holds.
    pub gap_warnings_emitted: u64,
    /// Subscribers that were dropped for a queue that was full or backed up.
    pub backpressure_discards: u64,
    pub subscriber_count: usize,
    pub history_size: usize,
    /// Heartbeats that the streams sent.
    pub heartbeat_total: u64,
    /// Events that were too big and were replaced by an `oversize_drop` notice.
    pub oversize_drops: u64,
    /// Calls of `emit` per event name, in the order the names first came. Past 100 names the new
    /// ones count under `__other__`.
    pub emit_by_type: IndexMap<String, u64>,
    pub latency_ms: Latency,
    pub schema_validate_mode: SchemaMode,
    pub schema_violation_total: u64,
}

impl StatsSnapshot {
    /// The dict of Python, with its keys in the order that `stats_snapshot()` writes them.
    pub fn to_json(&self) -> Value {
        let by_type: Map<String, Value> = self
            .emit_by_type
            .iter()
            .map(|(name, count)| (name.clone(), json!(count)))
            .collect();
        json!({
            "emit_total": self.emit_total,
            "latest_event_id": self.latest_event_id,
            "gap_warnings_emitted": self.gap_warnings_emitted,
            "backpressure_discards": self.backpressure_discards,
            "subscriber_count": self.subscriber_count,
            "history_size": self.history_size,
            "heartbeat_total": self.heartbeat_total,
            "oversize_drops": self.oversize_drops,
            "emit_by_type": by_type,
            "latency_ms": {
                "p50_ms": self.latency_ms.p50_ms,
                "p95_ms": self.latency_ms.p95_ms,
                "count": self.latency_ms.count,
            },
            "schema_validate_mode": self.schema_validate_mode.as_str(),
            "schema_violation_total": self.schema_violation_total,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keys_come_in_the_order_of_python() {
        let mut by_type = IndexMap::new();
        by_type.insert("b".to_owned(), 2);
        by_type.insert("a".to_owned(), 1);
        let stats = StatsSnapshot {
            emit_total: 3,
            latest_event_id: 3,
            gap_warnings_emitted: 0,
            backpressure_discards: 0,
            subscriber_count: 1,
            history_size: 3,
            heartbeat_total: 0,
            oversize_drops: 0,
            emit_by_type: by_type,
            latency_ms: Latency {
                p50_ms: None,
                p95_ms: None,
                count: 0,
            },
            schema_validate_mode: SchemaMode::Off,
            schema_violation_total: 0,
        };
        assert_eq!(
            stats.to_json().to_string(),
            concat!(
                r#"{"emit_total":3,"latest_event_id":3,"gap_warnings_emitted":0,"#,
                r#""backpressure_discards":0,"subscriber_count":1,"history_size":3,"#,
                r#""heartbeat_total":0,"oversize_drops":0,"emit_by_type":{"b":2,"a":1},"#,
                r#""latency_ms":{"p50_ms":null,"p95_ms":null,"count":0},"#,
                r#""schema_validate_mode":"off","schema_violation_total":0}"#
            )
        );
    }
}
