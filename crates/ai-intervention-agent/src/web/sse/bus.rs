//! The bus: `_SSEBus` of `web_ui_routes/task.py`.
//!
//! Every event gets the next id, goes into a ring of the last 128 events, and goes into the queue
//! of each subscriber. A queue holds 64 frames. A subscriber that stops reading is cut off when
//! its queue reaches 48 frames or is full, and its stream ends after the frames that it still
//! holds. A client that comes back with `Last-Event-ID` gets the events that it missed from the
//! ring, or a `gap_warning` when the ring no longer reaches back that far.
//!
//! Python guards the counters and the ring with one lock and fills the queues outside it. Here one
//! lock covers an `emit` and a `subscribe` from start to end, so a reader never sees half of
//! either. The order of events in each queue is the order of the ids.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use indexmap::IndexMap;
use serde_json::Value;
use tokio::sync::Notify;
use tokio::time::{Instant, timeout_at};

use crate::clock::Clock;
use crate::tasks::schemas::validate_payload;

use super::format;
use super::forward::Forwarder;
use super::latency::{Latency, LatencyRing};
use super::mode::SchemaMode;
use super::stats::StatsSnapshot;

/// Frames that a subscriber's queue holds (`_QUEUE_MAXSIZE`).
pub const QUEUE_MAXSIZE: usize = 64;
/// A subscriber whose queue has this many frames after an `emit` is cut off
/// (`_BACKPRESSURE_THRESHOLD`, three quarters of the queue).
pub const BACKPRESSURE_THRESHOLD: usize = QUEUE_MAXSIZE * 3 / 4;
/// Events that the ring remembers (`_HISTORY_MAXLEN`).
pub const HISTORY_MAXLEN: usize = 128;
/// The most UTF-8 bytes that the payload of one event may have (`_OVERSIZE_LIMIT_BYTES`).
pub const OVERSIZE_LIMIT_BYTES: usize = 256 * 1024;
/// Distinct event names that `emit_by_type` counts before it pools the rest
/// (`_EMIT_BY_TYPE_MAX_CARDINALITY`).
pub const EMIT_BY_TYPE_MAX_CARDINALITY: usize = 100;
/// The name that the pooled counts go under (`_EMIT_BY_TYPE_OVERFLOW_BUCKET`).
pub const EMIT_BY_TYPE_OVERFLOW_BUCKET: &str = "__other__";
/// The event that tells a client that the ring has lost what it missed.
pub const GAP_WARNING: &str = "gap_warning";
/// The event that stands in for one whose payload was too big.
pub const OVERSIZE_DROP: &str = "oversize_drop";

/// One event as the bus keeps it: Python's payload dict without `data`, which only a failed
/// serialization would read.
#[derive(Debug)]
pub struct Event {
    /// The id of the `id:` line. The gap warning has -1 and no line.
    pub id: i64,
    pub event_type: String,
    /// The text after `data:`.
    pub serialized: String,
    /// When `emit` stamped it, in nanoseconds of the monotonic clock. The gap warning has none,
    /// so a stream does not time it.
    pub emit_ns: Option<i64>,
}

/// What a subscriber finds in its queue.
#[derive(Debug)]
enum Item {
    Event(Arc<Event>),
    /// `_SSE_DISCONNECT_SENTINEL`: the bus cut this subscriber off. The stream ends here.
    Disconnect,
}

/// The result of one read of a subscription.
#[derive(Debug)]
pub enum Next {
    Event(Arc<Event>),
    /// The bus cut the subscriber off. Nothing follows.
    Disconnected,
    /// Nothing came before the time ran out. The stream answers with a heartbeat.
    TimedOut,
}

/// `queue.Queue(maxsize=64)`.
struct Queue {
    items: Mutex<VecDeque<Item>>,
    ready: Notify,
}

impl Queue {
    fn new() -> Self {
        Self {
            items: Mutex::new(VecDeque::with_capacity(QUEUE_MAXSIZE)),
            ready: Notify::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, VecDeque<Item>> {
        self.items.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `put_nowait`. `false` when the queue is full. The reader wakes when this succeeds.
    fn put(&self, item: Item) -> bool {
        let mut items = self.lock();
        if items.len() >= QUEUE_MAXSIZE {
            return false;
        }
        items.push_back(item);
        drop(items);
        self.ready.notify_one();
        true
    }

    /// The sentinel always gets in: a full queue gives up its oldest frame for it.
    fn put_disconnect(&self) {
        let mut items = self.lock();
        while items.len() >= QUEUE_MAXSIZE {
            items.pop_front();
        }
        items.push_back(Item::Disconnect);
        drop(items);
        self.ready.notify_one();
    }

    fn len(&self) -> usize {
        self.lock().len()
    }

    fn pop(&self) -> Option<Item> {
        self.lock().pop_front()
    }
}

#[derive(Default)]
struct State {
    next_id: i64,
    history: VecDeque<Arc<Event>>,
    subscribers: HashMap<u64, Arc<Queue>>,
    next_subscriber: u64,
    emit_total: u64,
    gap_warnings_emitted: u64,
    backpressure_discards: u64,
    heartbeat_total: u64,
    oversize_drops: u64,
    emit_by_type: IndexMap<String, u64>,
    emit_by_type_cap_hit_warned: bool,
    schema_violation_total: u64,
    latency: LatencyRing,
}

pub(super) struct Inner {
    clock: Arc<dyn Clock>,
    mode: SchemaMode,
    state: Mutex<State>,
    /// The task that feeds `task_changed` events. It stops with the bus.
    pub(super) forwarder: Mutex<Option<Forwarder>>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        let slot = self
            .forwarder
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(forwarder) = slot.take() {
            forwarder.stop();
        }
    }
}

/// The bus. Cheap to clone: it is one `Arc`.
#[derive(Clone)]
pub struct EventBus(pub(super) Arc<Inner>);

impl EventBus {
    /// A bus on `clock` with the schema mode of the environment.
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self::with_mode(clock, SchemaMode::from_env())
    }

    /// A bus with the mode given, which a test needs to stay clear of the environment.
    pub fn with_mode(clock: Arc<dyn Clock>, mode: SchemaMode) -> Self {
        Self(Arc::new(Inner {
            clock,
            mode,
            state: Mutex::new(State::default()),
            forwarder: Mutex::new(None),
        }))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `time.monotonic_ns()` on the clock of the bus.
    pub fn now_ns(&self) -> i64 {
        (self.0.clock.monotonic_seconds() * 1e9).round() as i64
    }

    /// `time.time()` on the clock of the bus.
    pub fn unix_seconds(&self) -> f64 {
        self.0.clock.unix_seconds()
    }

    /// `emit(event_type, data)`: give the event the next id, remember it, and queue it for every
    /// subscriber. `Value::Null` stands for the `None` of Python. A payload that is false, zero
    /// or empty goes out as `{}`.
    ///
    /// A payload of more than 256 KiB of UTF-8 is replaced by an `oversize_drop` event that names
    /// the original. It still takes an id and still counts.
    pub fn emit(&self, event_type: &str, data: &Value) {
        if self.0.mode != SchemaMode::Off {
            let violations = validate_payload(event_type, Some(data));
            if !violations.is_empty() {
                for violation in &violations {
                    if self.0.mode == SchemaMode::Strict {
                        tracing::error!("SSE schema strict violation: {violation}");
                    } else {
                        tracing::warn!("SSE schema warn violation: {violation}");
                    }
                }
                self.state().schema_violation_total += 1;
            }
        }

        let mut serialized = format::serialize_payload(data);
        let mut event_type = event_type;
        let (exceeds, payload_bytes) =
            format::utf8_exceeds_limit(&serialized, OVERSIZE_LIMIT_BYTES);
        if exceeds {
            self.state().oversize_drops += 1;
            serialized =
                format::oversize_drop_payload(event_type, payload_bytes, OVERSIZE_LIMIT_BYTES);
            event_type = OVERSIZE_DROP;
        }

        let emit_ns = self.now_ns();
        let mut state = self.state();
        state.next_id += 1;
        state.emit_total += 1;
        let overflows = !state.emit_by_type.contains_key(event_type)
            && state.emit_by_type.len() >= EMIT_BY_TYPE_MAX_CARDINALITY;
        if overflows {
            if !state.emit_by_type_cap_hit_warned {
                tracing::warn!(
                    "SSE _emit_by_type cap ({EMIT_BY_TYPE_MAX_CARDINALITY} distinct event_type) \
                     hit; further new event_type emits will be accumulated under \
                     {EMIT_BY_TYPE_OVERFLOW_BUCKET:?} bucket. First overflow event_type: \
                     {event_type:?}. Consider raising _EMIT_BY_TYPE_MAX_CARDINALITY or auditing \
                     emit-site code for runaway dynamic event_type strings."
                );
                state.emit_by_type_cap_hit_warned = true;
            }
            *state
                .emit_by_type
                .entry(EMIT_BY_TYPE_OVERFLOW_BUCKET.to_owned())
                .or_insert(0) += 1;
        } else {
            *state.emit_by_type.entry(event_type.to_owned()).or_insert(0) += 1;
        }

        let event = Arc::new(Event {
            id: state.next_id,
            event_type: event_type.to_owned(),
            serialized,
            emit_ns: Some(emit_ns),
        });
        if state.history.len() == HISTORY_MAXLEN {
            state.history.pop_front();
        }
        state.history.push_back(Arc::clone(&event));

        let mut dead = Vec::new();
        for (key, queue) in &state.subscribers {
            if !queue.put(Item::Event(Arc::clone(&event))) || queue.len() >= BACKPRESSURE_THRESHOLD
            {
                dead.push(*key);
            }
        }
        for key in &dead {
            if let Some(queue) = state.subscribers.remove(key) {
                queue.put_disconnect();
            }
        }
        state.backpressure_discards += dead.len() as u64;
    }

    /// `subscribe(after_id)`: a queue of frames for one stream.
    ///
    /// * `None`: the frames that come from now on.
    /// * An id that the ring still reaches (`oldest - 1 <= after_id < latest`): the events with a
    ///   greater id first, as many as the queue holds, from the oldest.
    /// * An id from before the ring (`after_id < oldest - 1`, which includes a negative one),
    ///   while the ring is not empty: a `gap_warning`, then the oldest 63 events of the ring.
    /// * An id at or past the latest: nothing. A server that restarted counts from 1 again, so
    ///   a client may hold an id that is greater than the latest.
    pub fn subscribe(&self, after_id: Option<i64>) -> Subscription {
        let queue = Arc::new(Queue::new());
        let mut state = self.state();

        let mut gap_after = None;
        let mut replay: Vec<Arc<Event>> = Vec::new();
        if let (Some(after_id), Some(oldest), Some(latest)) =
            (after_id, state.history.front(), state.history.back())
        {
            if after_id < oldest.id - 1 {
                gap_after = Some(after_id);
                replay.extend(state.history.iter().take(QUEUE_MAXSIZE - 1).cloned());
            } else if after_id < latest.id {
                replay.extend(state.history.iter().filter(|e| e.id > after_id).cloned());
            }
        }
        if gap_after.is_some() {
            state.gap_warnings_emitted += 1;
        }

        if let Some(after_id) = gap_after {
            queue.put(Item::Event(Arc::new(Event {
                id: -1,
                event_type: GAP_WARNING.to_owned(),
                serialized: format::gap_warning_payload(after_id),
                emit_ns: None,
            })));
        }
        for event in replay {
            if !queue.put(Item::Event(event)) {
                break;
            }
        }

        let key = state.next_subscriber;
        state.next_subscriber += 1;
        state.subscribers.insert(key, Arc::clone(&queue));
        drop(state);
        Subscription {
            bus: self.clone(),
            key,
            queue,
        }
    }

    fn unsubscribe(&self, key: u64) {
        self.state().subscribers.remove(&key);
    }

    /// `bump_heartbeat`: a stream sent a heartbeat.
    pub fn bump_heartbeat(&self) {
        self.state().heartbeat_total += 1;
    }

    /// `record_emit_to_deliver_latency_ns`.
    pub fn record_latency_ns(&self, latency_ns: i64) {
        self.state().latency.record(latency_ns);
    }

    /// `subscriber_count`.
    pub fn subscriber_count(&self) -> usize {
        self.state().subscribers.len()
    }

    /// `latest_event_id`: the id of the last event, 0 before the first.
    pub fn latest_event_id(&self) -> i64 {
        self.state().next_id
    }

    /// `history_snapshot`: the ring, oldest first.
    pub fn history_snapshot(&self) -> Vec<Arc<Event>> {
        self.state().history.iter().cloned().collect()
    }

    /// `stats_snapshot`.
    pub fn stats_snapshot(&self) -> StatsSnapshot {
        let state = self.state();
        let latency: Latency = state.latency.snapshot();
        StatsSnapshot {
            emit_total: state.emit_total,
            latest_event_id: state.next_id.max(0) as u64,
            gap_warnings_emitted: state.gap_warnings_emitted,
            backpressure_discards: state.backpressure_discards,
            subscriber_count: state.subscribers.len(),
            history_size: state.history.len(),
            heartbeat_total: state.heartbeat_total,
            oversize_drops: state.oversize_drops,
            emit_by_type: state.emit_by_type.clone(),
            latency_ms: latency,
            schema_validate_mode: self.0.mode,
            schema_violation_total: state.schema_violation_total,
        }
    }
}

/// One stream's place on the bus. Dropping it takes the queue off the bus, as the `finally` of
/// the generator does.
pub struct Subscription {
    bus: EventBus,
    key: u64,
    queue: Arc<Queue>,
}

impl Subscription {
    /// The next frame, waiting at most `wait` for one (`q.get(timeout=wait)`). The wait starts
    /// when the call starts.
    pub async fn next(&mut self, wait: Duration) -> Next {
        let deadline = Instant::now() + wait;
        loop {
            if let Some(item) = self.queue.pop() {
                return Self::read(item);
            }
            if timeout_at(deadline, self.queue.ready.notified())
                .await
                .is_err()
            {
                return Next::TimedOut;
            }
        }
    }

    /// `get_nowait()`: the next frame if one is waiting.
    pub fn try_next(&mut self) -> Option<Next> {
        self.queue.pop().map(Self::read)
    }

    fn read(item: Item) -> Next {
        match item {
            Item::Event(event) => Next::Event(event),
            Item::Disconnect => Next::Disconnected,
        }
    }

    /// How many frames wait in the queue (`qsize()`).
    pub fn queued(&self) -> usize {
        self.queue.len()
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.bus.unsubscribe(self.key);
    }
}
