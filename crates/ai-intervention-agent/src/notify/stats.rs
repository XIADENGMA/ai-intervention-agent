//! What the manager counts about its sends: totals, one record for each channel, and the latency
//! histogram of each channel. Port of the `_stats` dictionary and of the histogram code in
//! `notification_manager.py`.

use indexmap::IndexMap;
use serde_json::{Map, Value};

/// The upper bounds of the latency buckets, in seconds. The `+Inf` bucket is added by the
/// snapshot, as the count.
pub const LATENCY_BUCKET_BOUNDS: [f64; 8] = [0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0];

/// Decimals of `success_rate` and `delivery_success_rate`.
const RATE_DIGITS: u32 = 4;
/// Decimals of `avg_latency_ms`.
const LATENCY_DIGITS: u32 = 2;

/// The record of one channel. The fields are in the order of the Python dictionary.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ProviderStats {
    pub attempts: u64,
    pub success: u64,
    pub failure: u64,
    pub last_success_at: Option<f64>,
    pub last_failure_at: Option<f64>,
    pub last_error: Option<String>,
    pub last_latency_ms: Option<u64>,
    pub latency_ms_total: u64,
    pub latency_ms_count: u64,
    pub success_streak: u64,
    pub failure_streak: u64,
}

impl ProviderStats {
    /// `success / attempts` to four decimals, or `None` before the first attempt.
    pub fn success_rate(&self) -> Option<f64> {
        (self.attempts > 0)
            .then(|| round_half_even(ratio(self.success, self.attempts), RATE_DIGITS))
    }

    /// The mean latency in milliseconds to two decimals, or `None` before the first timing.
    pub fn avg_latency_ms(&self) -> Option<f64> {
        (self.latency_ms_count > 0).then(|| {
            round_half_even(
                ratio(self.latency_ms_total, self.latency_ms_count),
                LATENCY_DIGITS,
            )
        })
    }

    /// An event asked for a channel that nothing is registered for.
    pub fn record_missing(&mut self, at: f64) {
        self.attempts += 1;
        self.record_failure(at, Some("provider_not_registered".to_owned()));
    }

    /// The channel is about to be called.
    pub fn record_attempt(&mut self) {
        self.attempts += 1;
    }

    /// The channel answered. `last_error` only counts when `ok` is false.
    pub fn record_answer(
        &mut self,
        ok: bool,
        latency_ms: u64,
        completed_at: f64,
        last_error: Option<String>,
    ) {
        self.last_latency_ms = Some(latency_ms);
        self.latency_ms_total += latency_ms;
        self.latency_ms_count += 1;
        if ok {
            self.success += 1;
            self.last_success_at = Some(completed_at);
            self.last_error = None;
            self.success_streak += 1;
            self.failure_streak = 0;
        } else {
            self.record_failure(completed_at, last_error);
        }
    }

    /// A failure. One that comes without an answer leaves the latency fields alone.
    pub fn record_failure(&mut self, at: f64, error: Option<String>) {
        self.failure += 1;
        self.last_failure_at = Some(at);
        self.last_error = error;
        self.failure_streak += 1;
        self.success_streak = 0;
    }

    /// The record as `get_status` shows it: the stored fields and the two derived rates.
    pub fn to_json(&self) -> Value {
        let mut map = Map::new();
        map.insert("attempts".into(), self.attempts.into());
        map.insert("success".into(), self.success.into());
        map.insert("failure".into(), self.failure.into());
        map.insert(
            "last_success_at".into(),
            optional_float(self.last_success_at),
        );
        map.insert(
            "last_failure_at".into(),
            optional_float(self.last_failure_at),
        );
        map.insert(
            "last_error".into(),
            self.last_error.clone().map_or(Value::Null, Value::from),
        );
        map.insert(
            "last_latency_ms".into(),
            self.last_latency_ms.map_or(Value::Null, Value::from),
        );
        map.insert("latency_ms_total".into(), self.latency_ms_total.into());
        map.insert("latency_ms_count".into(), self.latency_ms_count.into());
        map.insert("success_streak".into(), self.success_streak.into());
        map.insert("failure_streak".into(), self.failure_streak.into());
        map.insert("success_rate".into(), optional_float(self.success_rate()));
        map.insert(
            "avg_latency_ms".into(),
            optional_float(self.avg_latency_ms()),
        );
        Value::Object(map)
    }
}

/// The totals of the manager, and the record of each channel in the order of its first use.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Stats {
    pub events_total: u64,
    pub events_succeeded: u64,
    pub events_failed: u64,
    pub attempts_total: u64,
    pub retries_scheduled: u64,
    pub last_event_id: Option<String>,
    pub last_event_at: Option<f64>,
    pub providers: IndexMap<String, ProviderStats>,
}

impl Stats {
    /// The record of a channel, made when the channel is first used.
    pub fn provider(&mut self, name: &str) -> &mut ProviderStats {
        self.providers.entry(name.to_owned()).or_default()
    }

    /// The `stats` object of `get_status`: the counters, the channels, and what follows from
    /// them (events finalized, events in flight, delivery success rate).
    pub fn to_json(&self) -> Value {
        let finalized = self.events_succeeded + self.events_failed;
        let mut map = Map::new();
        map.insert("events_total".into(), self.events_total.into());
        map.insert("events_succeeded".into(), self.events_succeeded.into());
        map.insert("events_failed".into(), self.events_failed.into());
        map.insert("attempts_total".into(), self.attempts_total.into());
        map.insert("retries_scheduled".into(), self.retries_scheduled.into());
        map.insert(
            "last_event_id".into(),
            self.last_event_id.clone().map_or(Value::Null, Value::from),
        );
        map.insert("last_event_at".into(), optional_float(self.last_event_at));
        map.insert(
            "providers".into(),
            Value::Object(
                self.providers
                    .iter()
                    .map(|(name, stats)| (name.clone(), stats.to_json()))
                    .collect(),
            ),
        );
        map.insert("events_finalized".into(), finalized.into());
        map.insert(
            "events_in_flight".into(),
            self.events_total.saturating_sub(finalized).into(),
        );
        map.insert(
            "delivery_success_rate".into(),
            optional_float(
                (finalized > 0)
                    .then(|| round_half_even(ratio(self.events_succeeded, finalized), RATE_DIGITS)),
            ),
        );
        Value::Object(map)
    }
}

/// How long the sends of one channel took.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LatencyHistogram {
    count: u64,
    sum_seconds: f64,
    buckets: [u64; LATENCY_BUCKET_BOUNDS.len()],
}

impl LatencyHistogram {
    /// Count one send. A negative duration (a clock that jumped back) is dropped. A bucket takes
    /// every duration up to its bound, as a Prometheus histogram does.
    pub fn record(&mut self, seconds: f64) {
        if seconds < 0.0 {
            return;
        }
        self.count += 1;
        self.sum_seconds += seconds;
        for (bucket, bound) in self.buckets.iter_mut().zip(LATENCY_BUCKET_BOUNDS) {
            if seconds <= bound {
                *bucket += 1;
            }
        }
    }

    pub fn snapshot(&self) -> LatencySnapshot {
        let mut buckets: Vec<(f64, u64)> = LATENCY_BUCKET_BOUNDS
            .iter()
            .copied()
            .zip(self.buckets.iter().copied())
            .collect();
        buckets.push((f64::INFINITY, self.count));
        LatencySnapshot {
            count: self.count,
            sum_seconds: self.sum_seconds,
            buckets,
        }
    }
}

/// A copy of one histogram. The last bucket is `+Inf` and holds the count.
#[derive(Debug, Clone, PartialEq)]
pub struct LatencySnapshot {
    pub count: u64,
    pub sum_seconds: f64,
    pub buckets: Vec<(f64, u64)>,
}

fn ratio(numerator: u64, denominator: u64) -> f64 {
    numerator as f64 / denominator as f64
}

fn optional_float(value: Option<f64>) -> Value {
    value.map_or(Value::Null, Value::from)
}

/// Python's `round(value, digits)` for a finite, non-negative `value`.
///
/// Python rounds the exact binary value half to even, which is not what `format!("{:.4}")`
/// promises at a tie: 1/32 is 0.03125 and Python gives 0.0312. The scaled value is an integer
/// divided by a power of two, so the rounding is done on integers.
fn round_half_even(value: f64, digits: u32) -> f64 {
    let bits = value.to_bits();
    let biased = i32::try_from((bits >> 52) & 0x7ff).unwrap_or(0);
    let fraction = bits & ((1u64 << 52) - 1);
    let (mantissa, exponent) = if biased == 0 {
        (fraction, -1074)
    } else {
        (fraction | (1u64 << 52), biased - 1075)
    };
    if exponent >= 0 {
        return value;
    }
    let scale = 10u128.pow(digits);
    let scaled = u128::from(mantissa) * scale;
    let shift = exponent.unsigned_abs();
    let rounded = if shift >= 128 {
        0
    } else {
        let quotient = scaled >> shift;
        let remainder = scaled & ((1u128 << shift) - 1);
        let half = 1u128 << (shift - 1);
        match remainder.cmp(&half) {
            std::cmp::Ordering::Less => quotient,
            std::cmp::Ordering::Greater => quotient + 1,
            std::cmp::Ordering::Equal => quotient + (quotient & 1),
        }
    };
    rounded as f64 / scale as f64
}
