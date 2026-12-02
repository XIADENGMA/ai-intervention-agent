//! The time from `emit` to the moment that a stream hands the frame to a client.
//!
//! The bus keeps the last 512 readings in nanoseconds. `stats_snapshot()` reports the median
//! and the 95th percentile in milliseconds, rounded to two places.

use std::collections::VecDeque;

/// How many readings the ring keeps (`_LATENCY_SAMPLES_MAXLEN`).
pub const SAMPLES_MAXLEN: usize = 512;

/// `SSELatencySnapshot`. With no reading both percentiles are `None`, which tells a bus that
/// has just started from one whose latency is zero.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Latency {
    pub p50_ms: Option<f64>,
    pub p95_ms: Option<f64>,
    pub count: usize,
}

/// The ring of readings.
#[derive(Debug, Default)]
pub struct LatencyRing {
    samples_ns: VecDeque<i64>,
}

impl LatencyRing {
    /// `record_emit_to_deliver_latency_ns`. A negative reading is dropped, so a clock that went
    /// back cannot spoil the percentiles. Zero is a reading.
    pub fn record(&mut self, latency_ns: i64) {
        if latency_ns < 0 {
            return;
        }
        if self.samples_ns.len() == SAMPLES_MAXLEN {
            self.samples_ns.pop_front();
        }
        self.samples_ns.push_back(latency_ns);
    }

    /// `_compute_latency_snapshot`: nearest rank, `sorted[int(count * pct)]` capped at the last
    /// index. Python has a hand-written branch for each count up to four. They all give what
    /// the general rule gives.
    pub fn snapshot(&self) -> Latency {
        let count = self.samples_ns.len();
        if count == 0 {
            return Latency {
                p50_ms: None,
                p95_ms: None,
                count: 0,
            };
        }
        let mut sorted: Vec<i64> = self.samples_ns.iter().copied().collect();
        sorted.sort_unstable();
        let last = count - 1;
        // The product is a float in Python too: `int(count * 0.95)` for 20 readings is 19.
        let p50 = last.min((count as f64 * 0.50) as usize);
        let p95 = last.min((count as f64 * 0.95) as usize);
        Latency {
            p50_ms: Some(round_ms(sorted[p50])),
            p95_ms: Some(round_ms(sorted[p95])),
            count,
        }
    }
}

/// `round(latency_ns / 1_000_000.0, 2)`.
pub fn round_ms(latency_ns: i64) -> f64 {
    round_to_two_places(latency_ns as f64 / 1_000_000.0)
}

/// Python's `round(value, 2)` for a float: the decimal text that is nearest to the exact binary
/// value, and an exact tie goes to the even digit. `format!` rounds the same way. Multiplying by
/// 100, rounding and dividing would not: `2.675` is a hair below the tie and must give `2.67`.
fn round_to_two_places(value: f64) -> f64 {
    format!("{value:.2}").parse().unwrap_or(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ring(values: &[i64]) -> LatencyRing {
        let mut ring = LatencyRing::default();
        for value in values {
            ring.record(*value);
        }
        ring
    }

    #[test]
    fn an_empty_ring_has_no_percentiles() {
        assert_eq!(
            LatencyRing::default().snapshot(),
            Latency {
                p50_ms: None,
                p95_ms: None,
                count: 0
            }
        );
    }

    #[test]
    fn small_counts_follow_the_general_rule() {
        let one = ring(&[3_000_000]).snapshot();
        assert_eq!(
            (one.p50_ms, one.p95_ms, one.count),
            (Some(3.0), Some(3.0), 1)
        );
        let two = ring(&[9_000_000, 1_000_000]).snapshot();
        assert_eq!((two.p50_ms, two.p95_ms), (Some(9.0), Some(9.0)));
        let three = ring(&[5_000_000, 1_000_000, 3_000_000]).snapshot();
        assert_eq!((three.p50_ms, three.p95_ms), (Some(3.0), Some(5.0)));
        let four = ring(&[4_000_000, 1_000_000, 3_000_000, 2_000_000]).snapshot();
        assert_eq!((four.p50_ms, four.p95_ms), (Some(3.0), Some(4.0)));
    }

    #[test]
    fn twenty_readings_put_p95_on_the_last_index() {
        let values: Vec<i64> = (1..=20).map(|n| n * 1_000_000).collect();
        let snapshot = ring(&values).snapshot();
        assert_eq!(snapshot.p50_ms, Some(11.0));
        assert_eq!(snapshot.p95_ms, Some(20.0));
    }

    #[test]
    fn a_negative_reading_is_dropped_and_zero_is_kept() {
        let snapshot = ring(&[-1, 0, -5]).snapshot();
        assert_eq!(snapshot.count, 1);
        assert_eq!(snapshot.p50_ms, Some(0.0));
    }

    #[test]
    fn the_ring_keeps_the_last_512() {
        let values: Vec<i64> = (0..600).map(|n| n * 1_000_000).collect();
        let snapshot = ring(&values).snapshot();
        assert_eq!(snapshot.count, SAMPLES_MAXLEN);
        // The oldest 88 readings are gone, so the smallest is 88 ms and the median index is 256.
        assert_eq!(snapshot.p50_ms, Some(344.0));
        assert_eq!(snapshot.p95_ms, Some(574.0));
    }

    #[test]
    fn rounding_follows_python() {
        // Exact ties go to the even digit: 0.125 is exact in binary.
        assert_eq!(round_ms(125_000), 0.12);
        assert_eq!(round_ms(375_000), 0.38);
        // 2.675 is below the tie in binary, so it rounds down.
        assert_eq!(round_ms(2_675_000), 2.67);
        assert_eq!(round_ms(1), 0.0);
        assert_eq!(round_ms(5_000), 0.01);
    }
}
