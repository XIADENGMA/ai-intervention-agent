//! Mirrors of `tests/test_notification_latency_histogram_r191.py` (16 cases) and
//! `tests/test_latency_invariant_r197.py` (10 cases): the latency histogram of each channel, its
//! text on the metrics route, and the rule that the millisecond totals and the histogram take the
//! same samples.
//!
//! The Python tests feed samples by calling private helpers of the singleton. A Rust manager has
//! no such door, so a test either calls the histogram type directly (the bucket arithmetic) or
//! sends through the real manager with a channel that takes a known time. The clock of the
//! manager is a test clock, so the time that a send takes is exact.
//!
//! Cases with no twin:
//!
//! - r191 `TestSafeWrapperDefensive` has three cases. Two make the Python wrapper catch an
//!   exception or a value that is no dict. The Rust snapshot is a typed value that cannot fail,
//!   so there is no path to test. The third (the wrapper returns data) is the route test
//!   `the_histogram_text_appears_after_a_send`.
//! - r191 `test_metric_endpoint_survives_safe_wrapper_failure` makes the wrapper raise. The part
//!   that holds without a failure (the other metrics are in the text when there is no histogram)
//!   is `the_other_metrics_stay_when_there_is_no_histogram`.
//! - r197 `TestSourceLevelLatencyPathColocation` has three cases that read the Python source for
//!   the lock block, the unit and the number of call sites. The rules behind them are checked on
//!   sends: both totals move in one send (`many_samples_leave_the_same_count_and_sum_on_both_paths`),
//!   the histogram takes seconds (`whole_seconds_convert_without_a_loss`), and a send counts once
//!   (the counts equal the number of sends).
//! - r197 uses a channel called `pushover` as its second channel. A Rust manager names channels
//!   by `NotificationType`, so the tests use the web channel.

mod gap_notify_support;

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use ai_intervention_agent::clock::Clock;
use ai_intervention_agent::config::model::NotificationConfig;
use ai_intervention_agent::notify::manager::NotificationManager;
use ai_intervention_agent::notify::models::{NotificationEvent, NotificationType};
use ai_intervention_agent::notify::providers::{Delivery, NotificationProvider, ProviderError};
use ai_intervention_agent::notify::settings::SettingsHandle;
use ai_intervention_agent::notify::stats::{
    LATENCY_BUCKET_BOUNDS, LatencyHistogram, LatencySnapshot,
};
use futures_util::future::BoxFuture;
use gap_notify_support::{Rig, send_on, stats_of};
use serde_json::json;

/// 1e-9 of r197: far below what a dashboard needs, and enough to catch two paths that took
/// different samples.
const EPSILON: f64 = 1e-9;

const FAMILY: &str = "aiia_notification_send_duration_seconds";

fn bucket(snapshot: &LatencySnapshot, upper: f64) -> u64 {
    snapshot
        .buckets
        .iter()
        .find(|(bound, _)| *bound == upper)
        .unwrap_or_else(|| panic!("a bucket of {upper}"))
        .1
}

fn recorded(durations: &[f64]) -> LatencySnapshot {
    let mut histogram = LatencyHistogram::default();
    for duration in durations {
        histogram.record(*duration);
    }
    histogram.snapshot()
}

// A channel that takes the time that a test says. It moves a clock while it sends.

struct Hook {
    kind: NotificationType,
    run: Box<dyn Fn() + Send + Sync>,
}

impl Hook {
    fn new(kind: NotificationType, run: impl Fn() + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self {
            kind,
            run: Box::new(run),
        })
    }
}

impl NotificationProvider for Hook {
    fn notification_type(&self) -> NotificationType {
        self.kind
    }

    fn send<'a>(
        &'a self,
        _event: &'a NotificationEvent,
    ) -> BoxFuture<'a, Result<Delivery, ProviderError>> {
        (self.run)();
        Box::pin(async { Ok(Delivery::sent()) })
    }
}

/// A clock that stands where a test puts it.
struct Stepped(AtomicU64);

impl Stepped {
    fn new() -> Arc<Self> {
        Arc::new(Self(AtomicU64::new(0f64.to_bits())))
    }

    fn set(&self, seconds: f64) {
        self.0.store(seconds.to_bits(), Ordering::SeqCst);
    }
}

impl Clock for Stepped {
    fn unix_seconds(&self) -> f64 {
        f64::from_bits(self.0.load(Ordering::SeqCst))
    }

    fn monotonic_seconds(&self) -> f64 {
        self.unix_seconds()
    }
}

/// A manager whose Bark and web channels take the time that `feed` asks for. A send starts at
/// the second 0 and ends at the second of its latency, so the latency in milliseconds is the
/// whole number that the test names.
struct Bench {
    manager: NotificationManager,
    clock: Arc<Stepped>,
    queues: Vec<(NotificationType, Arc<Mutex<VecDeque<u64>>>)>,
}

impl Bench {
    fn new() -> Self {
        let clock = Stepped::new();
        let config = NotificationConfig {
            retry_count: 0,
            ..NotificationConfig::default()
        };
        let manager = NotificationManager::new(SettingsHandle::new(config), clock.clone(), None);
        let mut queues = Vec::new();
        for kind in [NotificationType::Bark, NotificationType::Web] {
            let queue: Arc<Mutex<VecDeque<u64>>> = Arc::default();
            let (moved, waits) = (clock.clone(), queue.clone());
            manager.register_provider(
                kind,
                Hook::new(kind, move || {
                    let ms = waits
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .pop_front()
                        .expect("a latency was queued");
                    moved.set(ms as f64 / 1000.0);
                }),
            );
            queues.push((kind, queue));
        }
        Self {
            manager,
            clock,
            queues,
        }
    }

    /// `_feed_sample`: one real send on `kind` that takes `latency_ms`.
    async fn feed(&self, kind: NotificationType, latency_ms: u64) {
        let (_, queue) = self
            .queues
            .iter()
            .find(|(known, _)| *known == kind)
            .expect("a channel");
        queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(latency_ms);
        self.clock.set(0.0);
        send_on(&self.manager, kind).await;
    }

    /// `_stats_count`.
    fn count(&self, name: &str) -> u64 {
        stats_of(&self.manager, name)["latency_ms_count"]
            .as_u64()
            .unwrap_or(0)
    }

    /// `_stats_sum_seconds`.
    fn sum_seconds(&self, name: &str) -> f64 {
        stats_of(&self.manager, name)["latency_ms_total"]
            .as_u64()
            .unwrap_or(0) as f64
            / 1000.0
    }

    fn histogram(&self, name: &str) -> Option<LatencySnapshot> {
        self.manager
            .get_provider_latency_histograms_snapshot()
            .shift_remove(name)
    }
}

fn near(left: f64, right: f64, delta: f64, what: &str) {
    assert!(
        (left - right).abs() <= delta,
        "{what}: {left} and {right} differ by more than {delta}"
    );
}

// r191, TestRecordProviderLatencyBucket

/// `test_single_recording_creates_state`.
#[test]
fn a_single_recording_creates_the_state() {
    let snapshot = recorded(&[0.5]);
    assert_eq!(snapshot.count, 1);
    near(snapshot.sum_seconds, 0.5, 1e-7, "sum");
}

/// `test_cumulative_buckets_increment_correctly`: a duration counts in every bucket whose bound
/// is at or above it. The sample is the bound in the middle of the list.
#[test]
fn the_buckets_are_cumulative() {
    let sample = LATENCY_BUCKET_BOUNDS[LATENCY_BUCKET_BOUNDS.len() / 2];
    let snapshot = recorded(&[sample]);
    for upper in LATENCY_BUCKET_BOUNDS {
        let expected = u64::from(sample <= upper);
        assert_eq!(
            bucket(&snapshot, upper),
            expected,
            "bucket {upper}: duration {sample}"
        );
    }
    assert_eq!(bucket(&snapshot, f64::INFINITY), 1);
}

/// `test_multiple_recordings_same_provider_accumulate`: one duration under the first bucket, one
/// on the middle bound and one over the last.
#[test]
fn several_recordings_of_one_channel_accumulate() {
    let first = LATENCY_BUCKET_BOUNDS[0] / 2.0;
    let middle = LATENCY_BUCKET_BOUNDS[LATENCY_BUCKET_BOUNDS.len() / 2];
    let last = LATENCY_BUCKET_BOUNDS[LATENCY_BUCKET_BOUNDS.len() - 1] + 1.0;
    let snapshot = recorded(&[first, middle, last]);
    assert_eq!(snapshot.count, 3);
    near(snapshot.sum_seconds, first + middle + last, 1e-7, "sum");
    assert_eq!(bucket(&snapshot, LATENCY_BUCKET_BOUNDS[0]), 1);
    assert_eq!(bucket(&snapshot, middle), 2);
    assert_eq!(
        bucket(
            &snapshot,
            LATENCY_BUCKET_BOUNDS[LATENCY_BUCKET_BOUNDS.len() - 1]
        ),
        2
    );
    assert_eq!(bucket(&snapshot, f64::INFINITY), 3);
}

/// `test_multiple_providers_independent_state`: Bark takes 0.5 s and the web channel 10 s.
#[tokio::test]
async fn two_channels_keep_their_own_state() {
    let bench = Bench::new();
    bench.feed(NotificationType::Bark, 500).await;
    bench.feed(NotificationType::Web, 10_000).await;
    let (bark, web) = (
        bench.histogram("bark").expect("a Bark histogram"),
        bench.histogram("web").expect("a web histogram"),
    );
    assert_eq!(
        bucket(&web, 0.5),
        0,
        "the web channel had no send under 0.5 s"
    );
    assert_eq!(bucket(&bark, 0.5), 1);
}

/// `test_negative_duration_silently_dropped`: a clock that jumped back must not touch the sum.
#[test]
fn a_negative_duration_is_dropped() {
    let snapshot = recorded(&[-0.5]);
    assert_eq!(snapshot.count, 0);
    assert_eq!(snapshot.sum_seconds, 0.0);
    assert!(snapshot.buckets.iter().all(|(_, count)| *count == 0));
}

// r191, TestProviderLatencySnapshot

/// `test_empty_dict_when_no_recordings`.
#[tokio::test]
async fn there_is_no_histogram_before_the_first_send() {
    let bench = Bench::new();
    assert!(
        bench
            .manager
            .get_provider_latency_histograms_snapshot()
            .is_empty()
    );
}

/// `test_snapshot_includes_inf_bucket_key`.
#[test]
fn the_snapshot_has_an_inf_bucket() {
    let snapshot = recorded(&[0.5]);
    assert!(
        snapshot
            .buckets
            .iter()
            .any(|(bound, _)| bound.is_infinite())
    );
    assert_eq!(snapshot.buckets.len(), LATENCY_BUCKET_BOUNDS.len() + 1);
}

/// `test_inf_bucket_value_equals_count`.
#[test]
fn the_inf_bucket_is_the_count() {
    let snapshot = recorded(&[0.05, 0.5, 5.0, 100.0]);
    assert_eq!(bucket(&snapshot, f64::INFINITY), snapshot.count);
    assert_eq!(snapshot.count, 4);
}

/// `test_snapshot_is_deep_copy`: what a caller does to a snapshot is not in the next one.
#[tokio::test]
async fn the_snapshot_is_a_copy() {
    let bench = Bench::new();
    bench.feed(NotificationType::Bark, 500).await;
    let mut snapshots = bench.manager.get_provider_latency_histograms_snapshot();
    let bark = snapshots.get_mut("bark").expect("a Bark histogram");
    bark.count = 9999;
    for (_, count) in &mut bark.buckets {
        *count = 9999;
    }
    let again = bench.histogram("bark").expect("a Bark histogram");
    assert_eq!(again.count, 1);
    assert_eq!(bucket(&again, 0.5), 1);
}

// r191, TestRenderMetricsIntegration and the first case of TestSafeWrapperDefensive

/// A rig whose channels advance its clock by the seconds that a send takes.
fn rig_with(channels: &[(NotificationType, f64)]) -> Rig {
    let rig = Rig::in_memory();
    rig.start_manager(&json!({"retry_count": 0}));
    for (kind, seconds) in channels {
        let (clock, seconds) = (rig.clock.clone(), *seconds);
        rig.state
            .notifier
            .register_provider(*kind, Hook::new(*kind, move || clock.advance(seconds)));
    }
    rig
}

async fn metrics_of(rig: &Rig) -> String {
    let answer = rig.get("/api/system/metrics").await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    answer.text
}

/// `test_no_histogram_output_when_no_recordings`.
#[tokio::test]
async fn there_is_no_histogram_text_before_the_first_send() {
    let rig = rig_with(&[]);
    assert!(!metrics_of(&rig).await.contains(FAMILY));
}

/// `test_histogram_appears_after_recording` and `test_returns_data_when_manager_works`: the text
/// of a channel that took 0.5 s.
#[tokio::test]
async fn the_histogram_text_appears_after_a_send() {
    let rig = rig_with(&[(NotificationType::Bark, 0.5)]);
    send_on(&rig.state.notifier, NotificationType::Bark).await;
    let text = metrics_of(&rig).await;
    for part in ["_bucket", "_sum", "_count"] {
        assert!(text.contains(&format!("{FAMILY}{part}")), "{part}: {text}");
    }
    assert!(text.contains(r#"provider="bark""#), "{text}");
}

/// `test_help_and_type_unique_for_multi_provider_output`: two channels, one family header.
#[tokio::test]
async fn help_and_type_are_written_once_for_two_channels() {
    let rig = rig_with(&[(NotificationType::Bark, 0.5), (NotificationType::Web, 5.0)]);
    send_on(&rig.state.notifier, NotificationType::Bark).await;
    send_on(&rig.state.notifier, NotificationType::Web).await;
    let text = metrics_of(&rig).await;
    assert_eq!(
        text.matches(&format!("# HELP {FAMILY} ")).count(),
        1,
        "{text}"
    );
    assert_eq!(
        text.matches(&format!("# TYPE {FAMILY} histogram")).count(),
        1,
        "{text}"
    );
    assert!(text.contains(r#"provider="bark""#) && text.contains(r#"provider="web""#));
}

/// The part of `test_metric_endpoint_survives_safe_wrapper_failure` that holds without a failure:
/// with no histogram, the other metrics are in the text.
#[tokio::test]
async fn the_other_metrics_stay_when_there_is_no_histogram() {
    let rig = rig_with(&[]);
    let text = metrics_of(&rig).await;
    assert!(text.contains("aiia_uptime_seconds"), "{text}");
    assert!(!text.contains(FAMILY));
}

// r197, TestLatencyStatsInvariantMath

/// `test_single_sample_invariant`: one send of 250 ms.
#[tokio::test]
async fn one_sample_leaves_the_same_count_and_sum_on_both_paths() {
    let bench = Bench::new();
    bench.feed(NotificationType::Bark, 250).await;
    let histogram = bench.histogram("bark").expect("a Bark histogram");
    assert_eq!(
        bench.count("bark"),
        histogram.count,
        "count after one sample"
    );
    near(
        bench.sum_seconds("bark"),
        histogram.sum_seconds,
        EPSILON,
        "sum after one sample",
    );
}

/// `test_multiple_samples_invariant`: seven sends, and the sum that the numbers give.
#[tokio::test]
async fn many_samples_leave_the_same_count_and_sum_on_both_paths() {
    let bench = Bench::new();
    let samples = [50u64, 100, 250, 500, 1000, 2000, 5000];
    for ms in samples {
        bench.feed(NotificationType::Bark, ms).await;
    }
    let histogram = bench.histogram("bark").expect("a Bark histogram");
    assert_eq!(bench.count("bark"), samples.len() as u64, "count is N");
    assert_eq!(
        bench.count("bark"),
        histogram.count,
        "count after N samples"
    );
    let expected = samples.iter().sum::<u64>() as f64 / 1000.0;
    near(bench.sum_seconds("bark"), expected, EPSILON, "ms totals");
    near(histogram.sum_seconds, expected, EPSILON, "histogram");
    near(
        bench.sum_seconds("bark"),
        histogram.sum_seconds,
        EPSILON,
        "the two sums agree",
    );
}

/// `test_int_to_float_unit_conversion_invariant`: whole seconds convert with no loss, so the two
/// sums are equal and not only close.
#[tokio::test]
async fn whole_seconds_convert_without_a_loss() {
    let bench = Bench::new();
    for ms in [1000u64, 2000, 5000, 10_000] {
        bench.feed(NotificationType::Bark, ms).await;
    }
    let histogram = bench.histogram("bark").expect("a Bark histogram");
    assert_eq!(bench.sum_seconds("bark"), histogram.sum_seconds);
    assert_eq!(histogram.sum_seconds, 18.0);
}

// r197, TestLatencyStatsMultiProviderIsolation

/// `test_separate_providers_track_independently`.
#[tokio::test]
async fn two_channels_track_independently() {
    let bench = Bench::new();
    for ms in [100u64, 200, 300] {
        bench.feed(NotificationType::Bark, ms).await;
    }
    for ms in [1000u64, 2000] {
        bench.feed(NotificationType::Web, ms).await;
    }
    assert_eq!(bench.count("bark"), 3);
    assert_eq!(bench.count("web"), 2);
    near(bench.sum_seconds("bark"), 0.6, EPSILON, "bark totals");
    near(bench.sum_seconds("web"), 3.0, EPSILON, "web totals");
    let (bark, web) = (
        bench.histogram("bark").expect("a Bark histogram"),
        bench.histogram("web").expect("a web histogram"),
    );
    assert_eq!((bark.count, web.count), (3, 2));
    near(bark.sum_seconds, 0.6, EPSILON, "bark histogram");
    near(web.sum_seconds, 3.0, EPSILON, "web histogram");
}

/// `test_cross_invariant_holds_per_provider`.
#[tokio::test]
async fn the_invariant_holds_for_each_channel() {
    let bench = Bench::new();
    bench.feed(NotificationType::Bark, 500).await;
    bench.feed(NotificationType::Web, 1500).await;
    for name in ["bark", "web"] {
        let histogram = bench.histogram(name).expect("a histogram");
        near(
            bench.sum_seconds(name),
            histogram.sum_seconds,
            EPSILON,
            name,
        );
        assert_eq!(bench.count(name), histogram.count, "{name}");
    }
}

// r197, TestLatencyStatsInvariantEdgeCases

/// `test_zero_samples_baseline`: before a send both paths say zero, and the channel is not in the
/// snapshot.
#[tokio::test]
async fn no_samples_leave_zeros_and_no_histogram() {
    let bench = Bench::new();
    assert_eq!(bench.count("bark"), 0);
    assert_eq!(bench.sum_seconds("bark"), 0.0);
    assert!(
        bench.histogram("bark").is_none(),
        "a channel appears with its first sample"
    );
}

/// `test_high_volume_float_accumulation_tolerance`: a thousand sends of 1 ms.
#[tokio::test]
async fn a_thousand_one_millisecond_samples_add_up() {
    let bench = Bench::new();
    for _ in 0..1000 {
        bench.feed(NotificationType::Bark, 1).await;
    }
    let histogram = bench.histogram("bark").expect("a Bark histogram");
    assert_eq!(bench.count("bark"), 1000);
    assert_eq!(bench.count("bark"), histogram.count);
    near(bench.sum_seconds("bark"), 1.0, EPSILON, "ms totals");
    near(histogram.sum_seconds, 1.0, 1e-12, "histogram");
    near(
        bench.sum_seconds("bark"),
        histogram.sum_seconds,
        1e-12,
        "float accumulation drift",
    );
}
