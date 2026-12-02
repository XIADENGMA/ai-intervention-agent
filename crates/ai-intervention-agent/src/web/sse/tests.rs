//! The bus on a clock that a test moves. Tokio's paused time stands in for the 25 seconds of the
//! heartbeat, so no test waits.

use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use serde_json::{Value, json};

use super::bus::{
    BACKPRESSURE_THRESHOLD, EMIT_BY_TYPE_MAX_CARDINALITY, EMIT_BY_TYPE_OVERFLOW_BUCKET,
    HISTORY_MAXLEN, OVERSIZE_LIMIT_BYTES, QUEUE_MAXSIZE,
};
use super::forward::Forwarder;
use super::latency::SAMPLES_MAXLEN;
use super::stream::{Frames, HEARTBEAT_AFTER, frames_checked};
use super::{EventBus, Next, SchemaMode, Subscription};
use crate::clock::ManualClock;
use crate::tasks::NewTask;
use crate::web::state::AppState;

const START_UNIX: f64 = 1_700_000_000.0;

fn bus_with(mode: SchemaMode) -> (EventBus, Arc<ManualClock>) {
    let clock = Arc::new(ManualClock::new(START_UNIX));
    (EventBus::with_mode(clock.clone(), mode), clock)
}

fn bus() -> (EventBus, Arc<ManualClock>) {
    bus_with(SchemaMode::Off)
}

fn emit_many(bus: &EventBus, count: usize) {
    for n in 1..=count {
        bus.emit("task_changed", &json!({ "n": n }));
    }
}

/// What a subscriber holds, as text: the id of an event (`-1` for the gap warning), `end` for the
/// cut-off, in queue order.
fn queued(subscription: &mut Subscription) -> Vec<String> {
    let mut out = Vec::new();
    while let Some(next) = subscription.try_next() {
        out.push(match next {
            Next::Event(event) if event.id < 0 => event.event_type.clone(),
            Next::Event(event) => event.id.to_string(),
            Next::Disconnected => "end".to_owned(),
            Next::TimedOut => "timeout".to_owned(),
        });
    }
    out
}

fn ids(range: std::ops::RangeInclusive<i64>) -> Vec<String> {
    range.map(|id| id.to_string()).collect()
}

fn gap_after(subscription: &mut Subscription) -> Option<Value> {
    match subscription.try_next() {
        Some(Next::Event(event)) if event.event_type == "gap_warning" => {
            Some(serde_json::from_str(&event.serialized).expect("a JSON payload"))
        }
        _ => None,
    }
}

// ---------------------------------------------------------------- ids and the ring

/// The tests below read these limits from the constants, so one test holds them to the numbers
/// that Python uses.
#[test]
fn the_limits_are_the_numbers_of_python() {
    assert_eq!(QUEUE_MAXSIZE, 64);
    assert_eq!(BACKPRESSURE_THRESHOLD, 48);
    assert_eq!(HISTORY_MAXLEN, 128);
    assert_eq!(OVERSIZE_LIMIT_BYTES, 262_144);
    assert_eq!(EMIT_BY_TYPE_MAX_CARDINALITY, 100);
    assert_eq!(EMIT_BY_TYPE_OVERFLOW_BUCKET, "__other__");
    assert_eq!(SAMPLES_MAXLEN, 512);
    assert_eq!(HEARTBEAT_AFTER, Duration::from_secs(25));
}

#[test]
fn ids_start_at_one_and_count_up() {
    let (bus, _) = bus();
    assert_eq!(bus.latest_event_id(), 0);
    emit_many(&bus, 3);
    assert_eq!(bus.latest_event_id(), 3);
    let history = bus.history_snapshot();
    assert_eq!(
        history.iter().map(|event| event.id).collect::<Vec<_>>(),
        [1, 2, 3]
    );
}

#[test]
fn the_ring_keeps_the_last_128_events() {
    let (bus, _) = bus();
    emit_many(&bus, HISTORY_MAXLEN + 2);
    let history = bus.history_snapshot();
    assert_eq!(history.len(), HISTORY_MAXLEN);
    assert_eq!(history.first().map(|event| event.id), Some(3));
    assert_eq!(history.last().map(|event| event.id), Some(130));
    let stats = bus.stats_snapshot();
    assert_eq!(stats.emit_total, 130);
    assert_eq!(stats.history_size, HISTORY_MAXLEN);
}

#[test]
fn an_event_keeps_its_serialized_text_and_a_falsy_payload_is_an_empty_object() {
    let (bus, _) = bus();
    bus.emit("a", &json!({"k": "\u{e9}", "n": [1, 2]}));
    for falsy in [
        json!(null),
        json!(false),
        json!(0),
        json!(""),
        json!([]),
        json!({}),
    ] {
        bus.emit("b", &falsy);
    }
    let texts: Vec<String> = bus
        .history_snapshot()
        .iter()
        .map(|event| event.serialized.clone())
        .collect();
    assert_eq!(texts[0], "{\"k\": \"\u{e9}\", \"n\": [1, 2]}");
    assert!(texts[1..].iter().all(|text| text == "{}"), "{texts:?}");
}

// ---------------------------------------------------------------- subscribe and replay

#[test]
fn a_plain_subscription_gets_only_what_comes_after() {
    let (bus, _) = bus();
    emit_many(&bus, 3);
    let mut sub = bus.subscribe(None);
    assert!(queued(&mut sub).is_empty());
    emit_many(&bus, 1);
    assert_eq!(queued(&mut sub), ["4"]);
    assert_eq!(bus.subscriber_count(), 1);
}

#[test]
fn replay_starts_after_each_id() {
    let (bus, _) = bus();
    emit_many(&bus, 10);
    for after in 0..=12_i64 {
        let mut sub = bus.subscribe(Some(after));
        let want = if after >= 10 {
            Vec::new()
        } else {
            ids(after + 1..=10)
        };
        assert_eq!(queued(&mut sub), want, "after {after}");
    }
    assert_eq!(bus.stats_snapshot().gap_warnings_emitted, 0);
}

#[test]
fn no_replay_and_no_gap_for_an_empty_ring() {
    let (bus, _) = bus();
    for after in [Some(-5), Some(0), Some(7), None] {
        let mut sub = bus.subscribe(after);
        assert!(queued(&mut sub).is_empty(), "{after:?}");
    }
    assert_eq!(bus.stats_snapshot().gap_warnings_emitted, 0);
}

#[test]
fn an_id_from_before_the_ring_gets_a_gap_warning_and_the_oldest_63() {
    let (bus, _) = bus();
    emit_many(&bus, 200);
    // The ring holds 73..=200.
    let mut sub = bus.subscribe(Some(10));
    assert_eq!(
        gap_after(&mut sub),
        Some(json!({"reason": "history_evicted", "after_id": 10}))
    );
    assert_eq!(queued(&mut sub), ids(73..=135));
    assert_eq!(bus.stats_snapshot().gap_warnings_emitted, 1);

    // The id just before the oldest is still covered, so there is no gap.
    let mut covered = bus.subscribe(Some(72));
    assert_eq!(queued(&mut covered), ids(73..=136));
    // One more back is a gap.
    let mut gap = bus.subscribe(Some(71));
    assert!(gap_after(&mut gap).is_some());
    assert_eq!(bus.stats_snapshot().gap_warnings_emitted, 2);
}

#[test]
fn a_negative_id_is_a_gap_when_the_ring_has_events() {
    let (bus, _) = bus();
    emit_many(&bus, 2);
    let mut sub = bus.subscribe(Some(-1));
    assert_eq!(
        gap_after(&mut sub),
        Some(json!({"reason": "history_evicted", "after_id": -1}))
    );
    assert_eq!(queued(&mut sub), ["1", "2"]);
}

#[test]
fn a_replay_longer_than_the_queue_keeps_the_oldest_64() {
    let (bus, _) = bus();
    emit_many(&bus, 100);
    let mut sub = bus.subscribe(Some(0));
    assert_eq!(queued(&mut sub), ids(1..=64));
}

#[test]
fn the_gap_warning_has_no_id_and_no_timestamp() {
    let (bus, _) = bus();
    emit_many(&bus, 200);
    let mut sub = bus.subscribe(Some(1));
    let Some(Next::Event(event)) = sub.try_next() else {
        panic!("the gap warning comes first");
    };
    assert_eq!(event.id, -1);
    assert_eq!(event.emit_ns, None);
    assert_eq!(
        event.serialized,
        r#"{"reason":"history_evicted","after_id":1}"#
    );
}

// ---------------------------------------------------------------- unsubscribe

#[test]
fn dropping_a_subscription_takes_it_off_the_bus() {
    let (bus, _) = bus();
    let first = bus.subscribe(None);
    let second = bus.subscribe(None);
    assert_eq!(bus.subscriber_count(), 2);
    drop(first);
    assert_eq!(bus.subscriber_count(), 1);
    emit_many(&bus, 1);
    drop(second);
    assert_eq!(bus.subscriber_count(), 0);
    // Emitting with no subscriber is fine and still takes an id.
    emit_many(&bus, 1);
    assert_eq!(bus.latest_event_id(), 2);
}

// ---------------------------------------------------------------- backpressure

#[test]
fn a_subscriber_that_never_reads_is_cut_off_at_48_frames() {
    let (bus, _) = bus();
    let mut slow = bus.subscribe(None);
    let mut fast = bus.subscribe(None);
    for n in 1..BACKPRESSURE_THRESHOLD {
        bus.emit("task_changed", &json!({ "n": n }));
        assert_eq!(queued(&mut fast).len(), 1);
    }
    assert_eq!(bus.subscriber_count(), 2);
    assert_eq!(bus.stats_snapshot().backpressure_discards, 0);

    bus.emit("task_changed", &json!({ "n": BACKPRESSURE_THRESHOLD }));
    assert_eq!(bus.subscriber_count(), 1);
    assert_eq!(bus.stats_snapshot().backpressure_discards, 1);
    // The frame that tipped it over is still delivered, then the stream ends.
    let mut want = ids(1..=BACKPRESSURE_THRESHOLD as i64);
    want.push("end".to_owned());
    assert_eq!(queued(&mut slow), want);
    assert_eq!(queued(&mut fast).len(), 1);

    // The slow one hears nothing more.
    emit_many(&bus, 1);
    assert!(queued(&mut slow).is_empty());
    assert_eq!(queued(&mut fast).len(), 1);
}

#[test]
fn a_full_queue_loses_its_oldest_frame_to_the_cut_off() {
    let (bus, _) = bus();
    emit_many(&bus, 64);
    // The replay fills the queue to 64.
    let mut sub = bus.subscribe(Some(0));
    assert_eq!(sub.queued(), QUEUE_MAXSIZE);
    // The next event does not fit, so the subscriber goes, the new event is lost for it, and its
    // oldest frame makes room for the end.
    emit_many(&bus, 1);
    assert_eq!(bus.subscriber_count(), 0);
    assert_eq!(bus.stats_snapshot().backpressure_discards, 1);
    let mut want = ids(2..=64);
    want.push("end".to_owned());
    assert_eq!(queued(&mut sub), want);
}

#[test]
fn several_dead_subscribers_count_one_each() {
    let (bus, _) = bus();
    let mut subs: Vec<Subscription> = (0..3).map(|_| bus.subscribe(None)).collect();
    emit_many(&bus, BACKPRESSURE_THRESHOLD);
    assert_eq!(bus.subscriber_count(), 0);
    assert_eq!(bus.stats_snapshot().backpressure_discards, 3);
    for sub in &mut subs {
        assert_eq!(queued(sub).len(), BACKPRESSURE_THRESHOLD + 1);
    }
}

// ---------------------------------------------------------------- oversize

/// `{"b": "` and `"}` take 9 bytes around the text.
const BLOB_FRAME_BYTES: usize = 9;

fn blob(len: usize) -> Value {
    json!({ "b": "x".repeat(len) })
}

#[test]
fn a_payload_over_256_kib_is_replaced_by_a_notice() {
    let (bus, _) = bus();
    let mut sub = bus.subscribe(None);
    let text_len = OVERSIZE_LIMIT_BYTES - BLOB_FRAME_BYTES + 1;
    bus.emit("task_changed", &blob(text_len));
    let history = bus.history_snapshot();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].id, 1);
    assert_eq!(history[0].event_type, "oversize_drop");
    assert_eq!(
        history[0].serialized,
        format!(
            r#"{{"original_event_type":"task_changed","size_bytes":{},"limit_bytes":{}}}"#,
            OVERSIZE_LIMIT_BYTES + 1,
            OVERSIZE_LIMIT_BYTES
        )
    );
    assert_eq!(queued(&mut sub), ["1"]);
    let stats = bus.stats_snapshot();
    assert_eq!(stats.oversize_drops, 1);
    assert_eq!(stats.emit_total, 1);
    assert_eq!(stats.emit_by_type.get("oversize_drop"), Some(&1));
    assert_eq!(stats.emit_by_type.get("task_changed"), None);
}

#[test]
fn a_payload_of_exactly_the_limit_goes_through() {
    let (bus, _) = bus();
    bus.emit(
        "task_changed",
        &blob(OVERSIZE_LIMIT_BYTES - BLOB_FRAME_BYTES),
    );
    assert_eq!(bus.history_snapshot()[0].event_type, "task_changed");
    assert_eq!(bus.stats_snapshot().oversize_drops, 0);
}

#[test]
fn the_limit_counts_bytes_and_not_characters() {
    let (bus, _) = bus();
    // Each of these characters takes three bytes, so 90000 of them pass 256 KiB although they
    // are far fewer than 262144 characters.
    bus.emit("task_changed", &json!({ "t": "\u{4e2d}".repeat(90_000) }));
    let event = &bus.history_snapshot()[0];
    assert_eq!(event.event_type, "oversize_drop");
    // `{"t": "` + 270000 bytes + `"}` = 7 + 270000 + 2.
    assert!(
        event.serialized.contains(r#""size_bytes":270009"#),
        "{}",
        event.serialized
    );
}

#[test]
fn the_notice_escapes_the_name_of_the_original() {
    let (bus, _) = bus();
    bus.emit("we\"ird\n\u{e9}", &blob(OVERSIZE_LIMIT_BYTES));
    let event = &bus.history_snapshot()[0];
    assert_eq!(event.event_type, "oversize_drop");
    let payload: Value = serde_json::from_str(&event.serialized).expect("JSON");
    assert_eq!(payload["original_event_type"], "we\"ird\n\u{e9}");
    // The notice keeps the name raw, as `ensure_ascii=False` does.
    assert!(event.serialized.contains("\\n\u{e9}"));
}

// ---------------------------------------------------------------- the counters by name

#[test]
fn counts_by_name_keep_the_order_of_first_use() {
    let (bus, _) = bus();
    for name in ["b", "a", "b", "c", "a", "b"] {
        bus.emit(name, &json!({"x": 1}));
    }
    let stats = bus.stats_snapshot();
    let pairs: Vec<(&str, u64)> = stats
        .emit_by_type
        .iter()
        .map(|(name, count)| (name.as_str(), *count))
        .collect();
    assert_eq!(pairs, [("b", 3), ("a", 2), ("c", 1)]);
}

#[test]
fn names_past_one_hundred_are_pooled() {
    let (bus, _) = bus();
    for n in 0..EMIT_BY_TYPE_MAX_CARDINALITY {
        bus.emit(&format!("type-{n}"), &json!({"x": 1}));
    }
    assert_eq!(bus.stats_snapshot().emit_by_type.len(), 100);
    bus.emit("one-more", &json!({"x": 1}));
    bus.emit("and-another", &json!({"x": 1}));
    // A name that is already counted keeps its own count.
    bus.emit("type-5", &json!({"x": 1}));
    let stats = bus.stats_snapshot();
    assert_eq!(stats.emit_by_type.len(), 101);
    assert_eq!(
        stats.emit_by_type.get(EMIT_BY_TYPE_OVERFLOW_BUCKET),
        Some(&2)
    );
    assert_eq!(stats.emit_by_type.get("type-5"), Some(&2));
    assert_eq!(stats.emit_by_type.get("one-more"), None);
    assert_eq!(stats.emit_total, 103);
}

#[test]
fn the_pool_counts_as_a_name_for_the_limit() {
    let (bus, _) = bus();
    for n in 0..99 {
        bus.emit(&format!("type-{n}"), &json!({"x": 1}));
    }
    // The 100th name is the pool itself, so the next new name goes into it.
    bus.emit(EMIT_BY_TYPE_OVERFLOW_BUCKET, &json!({"x": 1}));
    bus.emit("fresh", &json!({"x": 1}));
    let stats = bus.stats_snapshot();
    assert_eq!(stats.emit_by_type.len(), 100);
    assert_eq!(
        stats.emit_by_type.get(EMIT_BY_TYPE_OVERFLOW_BUCKET),
        Some(&2)
    );
    assert_eq!(stats.emit_by_type.get("fresh"), None);
}

// ---------------------------------------------------------------- schema mode

fn bad_task_changed() -> Value {
    json!({"task_id": "t1"})
}

fn good_task_changed() -> Value {
    json!({
        "task_id": "t1",
        "old_status": null,
        "new_status": "active",
        "stats": {"total": 1, "pending": 0, "active": 1, "completed": 0, "max": 10},
    })
}

#[test]
fn off_does_not_check() {
    let (bus, _) = bus_with(SchemaMode::Off);
    bus.emit("task_changed", &bad_task_changed());
    let stats = bus.stats_snapshot();
    assert_eq!(stats.schema_violation_total, 0);
    assert_eq!(stats.schema_validate_mode, SchemaMode::Off);
}

#[test]
fn warn_and_strict_count_one_per_emit_and_still_send_the_event() {
    for mode in [SchemaMode::Warn, SchemaMode::Strict] {
        let (bus, _) = bus_with(mode);
        let mut sub = bus.subscribe(None);
        // Several missing fields still count once.
        bus.emit("task_changed", &bad_task_changed());
        bus.emit("task_changed", &Value::Null);
        bus.emit("task_changed", &good_task_changed());
        let stats = bus.stats_snapshot();
        assert_eq!(stats.schema_violation_total, 2, "{mode:?}");
        assert_eq!(stats.schema_validate_mode, mode);
        assert_eq!(queued(&mut sub), ["1", "2", "3"], "{mode:?}");
    }
}

// ---------------------------------------------------------------- the stream

async fn text(frames: &mut Frames) -> Option<String> {
    let chunk = frames.next().await?.expect("a chunk");
    Some(String::from_utf8(chunk.to_vec()).expect("UTF-8"))
}

fn no_check() -> Option<fn() -> bool> {
    None
}

#[tokio::test(start_paused = true)]
async fn a_stream_opens_with_a_comment_and_sends_events_with_their_ids() {
    let (bus, _) = bus();
    let mut stream = frames_checked(bus.clone(), bus.subscribe(None), no_check());
    assert_eq!(text(&mut stream).await.as_deref(), Some(": connected\n\n"));
    bus.emit("task_changed", &json!({"task_id": "t1"}));
    bus.emit("config_changed", &Value::Null);
    assert_eq!(
        text(&mut stream).await.as_deref(),
        Some("id: 1\nevent: task_changed\ndata: {\"task_id\": \"t1\"}\n\n")
    );
    assert_eq!(
        text(&mut stream).await.as_deref(),
        Some("id: 2\nevent: config_changed\ndata: {}\n\n")
    );
}

#[tokio::test(start_paused = true)]
async fn a_quiet_stream_sends_a_heartbeat_after_25_seconds() {
    let (bus, clock) = bus();
    let mut stream = frames_checked(bus.clone(), bus.subscribe(None), no_check());
    assert_eq!(text(&mut stream).await.as_deref(), Some(": connected\n\n"));
    clock.advance(25.75);
    let started = tokio::time::Instant::now();
    assert_eq!(
        text(&mut stream).await.as_deref(),
        Some("event: heartbeat\ndata: {\"ts_unix\":1700000025}\n\n")
    );
    assert_eq!(started.elapsed(), Duration::from_secs(25));
    assert_eq!(bus.stats_snapshot().heartbeat_total, 1);
    // The next heartbeat waits another 25 seconds from the one before.
    assert!(text(&mut stream).await.is_some());
    assert_eq!(started.elapsed(), Duration::from_secs(50));
    assert_eq!(bus.stats_snapshot().heartbeat_total, 2);
}

#[tokio::test(start_paused = true)]
async fn an_event_resets_the_wait_for_the_heartbeat() {
    let (bus, _) = bus();
    let mut stream = frames_checked(bus.clone(), bus.subscribe(None), no_check());
    text(&mut stream).await;
    tokio::time::advance(Duration::from_secs(20)).await;
    bus.emit("task_changed", &json!({"task_id": "t"}));
    assert!(
        text(&mut stream)
            .await
            .expect("event")
            .starts_with("id: 1\n")
    );
    let started = tokio::time::Instant::now();
    assert!(
        text(&mut stream)
            .await
            .expect("heartbeat")
            .starts_with("event: heartbeat")
    );
    assert_eq!(started.elapsed(), Duration::from_secs(25));
}

#[tokio::test(start_paused = true)]
async fn the_cut_off_ends_the_stream_after_the_queued_frames() {
    let (bus, _) = bus();
    let mut stream = frames_checked(bus.clone(), bus.subscribe(None), no_check());
    text(&mut stream).await;
    emit_many(&bus, BACKPRESSURE_THRESHOLD);
    for id in 1..=BACKPRESSURE_THRESHOLD {
        let frame = text(&mut stream).await.expect("a queued frame");
        assert!(frame.starts_with(&format!("id: {id}\n")), "{frame}");
    }
    assert_eq!(text(&mut stream).await, None);
    assert_eq!(bus.subscriber_count(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_replayed_gap_arrives_as_a_frame_without_an_id() {
    let (bus, _) = bus();
    emit_many(&bus, 200);
    let mut stream = frames_checked(bus.clone(), bus.subscribe(Some(5)), no_check());
    text(&mut stream).await;
    assert_eq!(
        text(&mut stream).await.as_deref(),
        Some("event: gap_warning\ndata: {\"reason\":\"history_evicted\",\"after_id\":5}\n\n")
    );
    assert!(
        text(&mut stream)
            .await
            .expect("replay")
            .starts_with("id: 73\n")
    );
}

#[tokio::test(start_paused = true)]
async fn an_event_without_a_name_is_sent_as_message() {
    let (bus, _) = bus();
    let mut stream = frames_checked(bus.clone(), bus.subscribe(None), no_check());
    text(&mut stream).await;
    bus.emit("", &json!({"a": 1}));
    assert_eq!(
        text(&mut stream).await.as_deref(),
        Some("id: 1\nevent: message\ndata: {\"a\": 1}\n\n")
    );
}

#[tokio::test(start_paused = true)]
async fn the_wall_ends_a_stream_at_its_next_event_or_heartbeat() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let (bus, _) = bus();
    let open = Arc::new(AtomicBool::new(true));
    let ask = {
        let open = Arc::clone(&open);
        move || open.load(Ordering::SeqCst)
    };
    let mut stream = frames_checked(bus.clone(), bus.subscribe(None), Some(ask));
    text(&mut stream).await;
    bus.emit("task_changed", &json!({"task_id": "t"}));
    assert!(text(&mut stream).await.is_some());
    // The token changes. The next event is not sent and the stream ends.
    open.store(false, Ordering::SeqCst);
    bus.emit("task_changed", &json!({"task_id": "t"}));
    assert_eq!(text(&mut stream).await, None);
    assert_eq!(bus.subscriber_count(), 0);

    // A quiet stream ends at the heartbeat that it does not send.
    open.store(true, Ordering::SeqCst);
    let mut quiet = frames_checked(
        bus.clone(),
        bus.subscribe(None),
        Some({
            let open = Arc::clone(&open);
            move || open.load(Ordering::SeqCst)
        }),
    );
    text(&mut quiet).await;
    open.store(false, Ordering::SeqCst);
    assert_eq!(text(&mut quiet).await, None);
    assert_eq!(bus.stats_snapshot().heartbeat_total, 0);
}

#[tokio::test(start_paused = true)]
async fn dropping_the_stream_takes_the_subscriber_off() {
    let (bus, _) = bus();
    let mut stream = frames_checked(bus.clone(), bus.subscribe(None), no_check());
    text(&mut stream).await;
    assert_eq!(bus.subscriber_count(), 1);
    drop(stream);
    assert_eq!(bus.subscriber_count(), 0);
}

// ---------------------------------------------------------------- latency

#[tokio::test(start_paused = true)]
async fn the_latency_runs_from_emit_to_the_frame() {
    let (bus, clock) = bus();
    let mut stream = frames_checked(bus.clone(), bus.subscribe(None), no_check());
    text(&mut stream).await;
    assert_eq!(bus.stats_snapshot().latency_ms.count, 0);
    bus.emit("task_changed", &json!({"task_id": "t"}));
    clock.advance(0.0015);
    text(&mut stream).await;
    let latency = bus.stats_snapshot().latency_ms;
    assert_eq!(latency.count, 1);
    assert_eq!(latency.p50_ms, Some(1.5));
    assert_eq!(latency.p95_ms, Some(1.5));
}

#[tokio::test(start_paused = true)]
async fn a_replayed_event_is_timed_from_its_first_emit() {
    let (bus, clock) = bus();
    bus.emit("task_changed", &json!({"task_id": "t"}));
    clock.advance(2.0);
    let mut stream = frames_checked(bus.clone(), bus.subscribe(Some(0)), no_check());
    text(&mut stream).await;
    text(&mut stream).await;
    assert_eq!(bus.stats_snapshot().latency_ms.p50_ms, Some(2000.0));
}

#[tokio::test(start_paused = true)]
async fn the_gap_warning_is_not_timed() {
    let (bus, _) = bus();
    emit_many(&bus, 200);
    let mut stream = frames_checked(bus.clone(), bus.subscribe(Some(1)), no_check());
    text(&mut stream).await;
    text(&mut stream).await;
    assert_eq!(bus.stats_snapshot().latency_ms.count, 0);
}

#[test]
fn a_negative_reading_is_dropped_and_the_clock_gives_whole_nanoseconds() {
    let (bus, clock) = bus();
    bus.record_latency_ns(-1);
    assert_eq!(bus.stats_snapshot().latency_ms.count, 0);
    clock.advance(0.000_001_5);
    assert_eq!(bus.now_ns(), 1_500);
}

// ---------------------------------------------------------------- the task queue

async fn until_emitted(bus: &EventBus, total: u64) {
    for _ in 0..200 {
        if bus.stats_snapshot().emit_total >= total {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("the bus did not reach {total} events");
}

#[tokio::test]
async fn a_task_change_becomes_a_task_changed_event() {
    let state = AppState::for_tests();
    let bus = &state.events;
    bus.ensure_task_forwarding(&state.tasks);
    state
        .tasks
        .add_task(NewTask::new("t1", "first"))
        .expect("the first task");
    until_emitted(bus, 1).await;
    let event = &bus.history_snapshot()[0];
    assert_eq!(event.id, 1);
    assert_eq!(event.event_type, "task_changed");
    assert_eq!(
        event.serialized,
        concat!(
            "{\"task_id\": \"t1\", \"old_status\": null, \"new_status\": \"active\", ",
            "\"stats\": {\"total\": 1, \"pending\": 0, \"active\": 1, \"completed\": 0, \"max\": 10}}"
        )
    );
}

#[tokio::test]
async fn changes_before_the_first_stream_never_reach_the_bus() {
    let state = AppState::for_tests();
    state
        .tasks
        .add_task(NewTask::new("early", "before anyone listens"))
        .expect("a task");
    state.events.ensure_task_forwarding(&state.tasks);
    state.events.settle().await;
    assert_eq!(state.events.latest_event_id(), 0);
    state
        .tasks
        .add_task(NewTask::new("late", "after"))
        .expect("a task");
    state.events.settle().await;
    assert_eq!(state.events.latest_event_id(), 1);
    assert_eq!(
        state.events.history_snapshot()[0].event_type,
        "task_changed"
    );
}

#[tokio::test]
async fn settle_waits_for_every_change_announced_before_it() {
    let state = AppState::for_tests();
    state.events.ensure_task_forwarding(&state.tasks);
    // The queue holds ten unanswered tasks.
    for n in 0..10 {
        state
            .tasks
            .add_task(NewTask::new(format!("t{n}"), "p"))
            .expect("a task");
    }
    state.events.settle().await;
    assert_eq!(state.events.stats_snapshot().emit_total, 10);
}

#[tokio::test]
async fn starting_the_forwarder_twice_changes_nothing() {
    let state = AppState::for_tests();
    state.events.ensure_task_forwarding(&state.tasks);
    state.events.ensure_task_forwarding(&state.tasks);
    state
        .tasks
        .add_task(NewTask::new("t1", "p"))
        .expect("a task");
    state.events.settle().await;
    assert_eq!(state.events.stats_snapshot().emit_total, 1);
}

#[tokio::test]
async fn the_forwarder_ends_with_the_bus() {
    let state = AppState::for_tests();
    let clock = Arc::new(ManualClock::new(START_UNIX));
    let bus = EventBus::with_mode(clock, SchemaMode::Off);
    bus.ensure_task_forwarding(&state.tasks);
    bus.settle().await;
    let running = bus
        .0
        .forwarder
        .lock()
        .expect("the lock")
        .as_ref()
        .map(Forwarder::abort_handle)
        .expect("a forwarder");
    let weak = Arc::downgrade(&bus.0);
    assert!(!running.is_finished());
    drop(bus);
    // The task holds the bus only weakly, so the bus is gone, and the task stops with it.
    assert!(weak.upgrade().is_none());
    for _ in 0..200 {
        if running.is_finished() {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("the forwarder outlived the bus");
}
