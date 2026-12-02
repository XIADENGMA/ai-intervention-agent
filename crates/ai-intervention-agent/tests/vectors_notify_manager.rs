//! Replays `contract/vectors/notify_manager.json.gz`, recorded from the manager of Python on a
//! simulated clock. Each scenario runs here on tokio's paused clock, with fake channels that
//! take time to answer and a clock that reads that same time, so the stamps in the stats and in
//! the in-flight file come out equal.

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ai_intervention_agent::clock::Clock;
use ai_intervention_agent::config::NotificationConfig;
use ai_intervention_agent::notify::entropy::Entropy;
use ai_intervention_agent::notify::inflight::{FILE_NAME, InflightStore, utc_isoformat};
use ai_intervention_agent::notify::manager::{
    ManagerOptions, Notice, NotificationManager, NotificationRequest,
};
use ai_intervention_agent::notify::models::{
    NotificationEvent, NotificationTrigger, NotificationType,
};
use ai_intervention_agent::notify::providers::{Delivery, NotificationProvider, ProviderError};
use ai_intervention_agent::notify::settings::SettingsHandle;
use ai_intervention_agent::notify::stats::{
    LatencyHistogram, LatencySnapshot, ProviderStats, Stats,
};
use aiia_contract::vectors::{self, Replay};
use futures_util::future::BoxFuture;
use serde_json::{Map, Value, json};
use tokio::time::Instant;

type Log = Arc<Mutex<Vec<Value>>>;

fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The clock of the scenario: the start time of the recording plus the time that tokio's paused
/// clock has moved.
struct PausedClock {
    origin: Instant,
    start: f64,
}

impl Clock for PausedClock {
    fn unix_seconds(&self) -> f64 {
        self.start + self.origin.elapsed().as_secs_f64()
    }

    fn monotonic_seconds(&self) -> f64 {
        self.origin.elapsed().as_secs_f64()
    }
}

/// The random values that the recording used, in the order that the manager asks for them.
struct Scripted {
    suffixes: Mutex<VecDeque<String>>,
    units: Mutex<VecDeque<f64>>,
}

impl Entropy for Scripted {
    fn event_suffix(&self) -> String {
        lock(&self.suffixes)
            .pop_front()
            .expect("the scenario scripts enough event suffixes")
    }

    fn unit(&self) -> f64 {
        lock(&self.units)
            .pop_front()
            .expect("the scenario scripts enough jitter values")
    }
}

struct Outcome {
    ok: bool,
    duration: f64,
    metadata: Vec<(String, Value)>,
    raise: Option<String>,
    shutdown: bool,
}

impl Outcome {
    fn from_json(value: &Value) -> Self {
        Self {
            ok: value["ok"].as_bool().unwrap_or(false),
            duration: value["duration"].as_f64().expect("duration"),
            metadata: value["metadata"]
                .as_object()
                .map(|map| map.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
                .unwrap_or_default(),
            raise: value["raise"].as_str().map(str::to_owned),
            shutdown: value["shutdown"].as_bool().unwrap_or(false),
        }
    }
}

/// The manager that a channel may shut down when its answer is due. The scenario sets it once
/// the manager exists.
type Home = Arc<Mutex<Option<NotificationManager>>>;

/// A channel that answers as its script says and logs what the manager asks of it.
struct Fake {
    kind: NotificationType,
    outcomes: Vec<Outcome>,
    default: Outcome,
    retract_result: bool,
    wait_result: bool,
    background_raises: Option<String>,
    calls: AtomicUsize,
    log: Log,
    clock: Arc<PausedClock>,
    home: Home,
}

impl Fake {
    fn new(
        kind: NotificationType,
        script: &Value,
        log: &Log,
        clock: &Arc<PausedClock>,
        home: &Home,
    ) -> Self {
        Self {
            kind,
            outcomes: script["outcomes"]
                .as_array()
                .map(|list| list.iter().map(Outcome::from_json).collect())
                .unwrap_or_default(),
            default: script.get("default").map_or(
                Outcome {
                    ok: true,
                    duration: 0.0,
                    metadata: Vec::new(),
                    raise: None,
                    shutdown: false,
                },
                Outcome::from_json,
            ),
            retract_result: script["retract_result"].as_bool().unwrap_or(true),
            wait_result: script["wait_result"].as_bool().unwrap_or(true),
            background_raises: script["background_raises"].as_str().map(str::to_owned),
            calls: AtomicUsize::new(0),
            log: Arc::clone(log),
            clock: Arc::clone(clock),
            home: Arc::clone(home),
        }
    }

    /// Log `fields`, then the channel and the time, in the order of the recorder.
    fn record(&self, fields: Value) {
        let Value::Object(mut entry) = fields else {
            panic!("a log entry is an object");
        };
        entry.insert("type".to_owned(), json!(self.kind.as_str()));
        entry.insert("t".to_owned(), json!(self.clock.unix_seconds()));
        lock(&self.log).push(Value::Object(entry));
    }
}

fn error_of(text: &str) -> ProviderError {
    let (type_name, message) = text.split_once(": ").unwrap_or((text, ""));
    ProviderError {
        type_name: type_name.to_owned(),
        message: message.to_owned(),
    }
}

impl NotificationProvider for Fake {
    fn notification_type(&self) -> NotificationType {
        self.kind
    }

    fn send<'a>(
        &'a self,
        event: &'a NotificationEvent,
    ) -> BoxFuture<'a, Result<Delivery, ProviderError>> {
        Box::pin(async move {
            let index = self.calls.fetch_add(1, Ordering::SeqCst);
            let outcome = self.outcomes.get(index).unwrap_or(&self.default);
            self.record(json!({"k": "send", "event": event.id, "retry": event.retry_count()}));
            if outcome.duration > 0.0 {
                tokio::time::sleep(Duration::from_secs_f64(outcome.duration)).await;
            }
            if outcome.shutdown {
                let manager = lock(&self.home)
                    .clone()
                    .expect("the scenario sets the manager before a channel shuts it down");
                manager.shutdown(false, Duration::ZERO).await;
            }
            if let Some(raise) = &outcome.raise {
                return Err(error_of(raise));
            }
            Ok(Delivery {
                ok: outcome.ok,
                metadata: outcome.metadata.clone(),
            })
        })
    }

    fn close(&self) {
        self.record(json!({"k": "close"}));
    }

    fn retract_in_background(&self, task_id: &str) -> Result<(), ProviderError> {
        self.record(json!({"k": "retract_background", "task": task_id}));
        match &self.background_raises {
            Some(raise) => Err(error_of(raise)),
            None => Ok(()),
        }
    }

    fn retract<'a>(&'a self, task_id: &'a str, timeout: Option<Duration>) -> BoxFuture<'a, bool> {
        self.record(json!({
            "k": "retract",
            "task": task_id,
            "timeout": timeout.map(|limit| limit.as_secs_f64()),
        }));
        Box::pin(std::future::ready(self.retract_result))
    }

    fn wait_for_retractions(&self, timeout: Duration) -> BoxFuture<'_, bool> {
        self.record(json!({"k": "wait", "timeout": timeout.as_secs_f64()}));
        Box::pin(std::future::ready(self.wait_result))
    }
}

fn kind_of(name: &str) -> NotificationType {
    NotificationType::from_value(name).unwrap_or_else(|| panic!("unknown channel {name}"))
}

/// What a callback logs for the event it is told about. `raising` callbacks log less and panic.
fn callback_for(
    event_name: &str,
    raising: bool,
    log: &Log,
    clock: &Arc<PausedClock>,
) -> Arc<dyn Fn(&Notice<'_>) + Send + Sync> {
    let (log, clock, event_name) = (Arc::clone(log), Arc::clone(clock), event_name.to_owned());
    Arc::new(move |notice: &Notice<'_>| {
        let (event, success_count) = match notice {
            Notice::Sent {
                event,
                success_count,
            } => (*event, Some(*success_count)),
            Notice::RetryScheduled { event } | Notice::Fallback { event } => (*event, None),
        };
        if raising {
            lock(&log).push(json!({
                "k": "callback",
                "name": "raising",
                "event": event.id,
                "t": clock.unix_seconds(),
            }));
            panic!("a callback that fails");
        }
        let mut entry = Map::new();
        entry.insert("k".to_owned(), json!("callback"));
        entry.insert("name".to_owned(), json!(event_name));
        entry.insert("event".to_owned(), json!(event.id));
        entry.insert("retry".to_owned(), json!(event.retry_count()));
        entry.insert("metadata".to_owned(), Value::Object(event.metadata.clone()));
        entry.insert("t".to_owned(), json!(clock.unix_seconds()));
        if let Some(count) = success_count {
            entry.insert("success_count".to_owned(), json!(count));
        }
        lock(&log).push(Value::Object(entry));
    })
}

/// A latency snapshot with the bounds as numbers and the last one as text, as the recorder
/// writes it.
fn snapshot_json(snapshot: &LatencySnapshot) -> Value {
    let buckets: Vec<Value> = snapshot
        .buckets
        .iter()
        .map(|(bound, count)| {
            let bound = if bound.is_infinite() {
                json!("+Inf")
            } else {
                json!(bound)
            };
            json!([bound, count])
        })
        .collect();
    json!({
        "count": snapshot.count,
        "sum_seconds": snapshot.sum_seconds,
        "buckets": buckets,
    })
}

fn histograms_of(manager: &NotificationManager) -> Value {
    let mut out = Map::new();
    for (name, snapshot) in manager.get_provider_latency_histograms_snapshot() {
        out.insert(name, snapshot_json(&snapshot));
    }
    Value::Object(out)
}

/// The settings of the step, laid over the settings now.
fn merged(current: &NotificationConfig, values: &Value) -> NotificationConfig {
    let mut map = match serde_json::to_value(current).expect("dump settings") {
        Value::Object(map) => map,
        other => panic!("settings are an object, not {other}"),
    };
    for (key, value) in values.as_object().expect("settings to set") {
        map.insert(key.clone(), value.clone());
    }
    serde_json::from_value(Value::Object(map)).expect("settings with the new values")
}

fn file_mode(path: &std::path::Path) -> Value {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(path).expect("metadata").permissions().mode();
        json!(mode & 0o7777)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Value::Null
    }
}

/// Run the steps of one scenario and return what each step leaves, as the recorder wrote it.
async fn run_steps(spec: &Value) -> Vec<Value> {
    let start = spec["start"].as_f64().expect("start");
    let origin = Instant::now();
    let clock = Arc::new(PausedClock { origin, start });
    let directory = tempfile::tempdir().expect("temp dir");
    let file = directory.path().join(FILE_NAME);
    if let Some(text) = spec["seed_file"].as_str() {
        fs::write(&file, text).expect("write the seed file");
    }

    let strings = |name: &str| -> VecDeque<String> {
        spec[name]
            .as_array()
            .expect("script")
            .iter()
            .map(|item| item.as_str().expect("text").to_owned())
            .collect()
    };
    let entropy = Arc::new(Scripted {
        suffixes: Mutex::new(strings("uuids")),
        units: Mutex::new(
            spec["units"]
                .as_array()
                .expect("units")
                .iter()
                .map(|item| item.as_f64().expect("number"))
                .collect(),
        ),
    });
    let config: NotificationConfig =
        serde_json::from_value(spec["config"].clone()).expect("scenario settings");
    let options = ManagerOptions {
        trigger_delay: Duration::from_secs_f64(
            spec["options"]["trigger_delay"].as_f64().unwrap_or(30.0),
        ),
        fallback_enabled: spec["options"]["fallback_enabled"]
            .as_bool()
            .unwrap_or(true),
    };
    let manager = NotificationManager::with_parts(
        SettingsHandle::new(config),
        clock.clone(),
        entropy,
        options,
        Some(directory.path()),
    );

    let log: Log = Arc::new(Mutex::new(Vec::new()));
    let home: Home = Arc::new(Mutex::new(Some(manager.clone())));
    let mut registered: HashMap<NotificationType, Arc<Fake>> = HashMap::new();
    for (name, script) in spec["providers"].as_object().expect("providers") {
        let kind = kind_of(name);
        let provider = Arc::new(Fake::new(kind, script, &log, &clock, &home));
        registered.insert(kind, Arc::clone(&provider));
        manager.register_provider(kind, provider);
    }
    for name in spec["callbacks"].as_array().expect("callbacks") {
        let name = name.as_str().expect("callback name");
        match name.strip_prefix("raising:") {
            Some(event_name) => {
                manager.add_callback(event_name, callback_for(event_name, true, &log, &clock));
            }
            None => manager.add_callback(name, callback_for(name, false, &log, &clock)),
        }
    }

    let mut out = Vec::new();
    for step in spec["steps"].as_array().expect("steps") {
        let result = match step["op"].as_str().expect("op") {
            "send" => {
                let mut ids = Vec::new();
                for _ in 0..step["repeat"].as_u64().unwrap_or(1) {
                    let mut request = NotificationRequest::new(
                        step["title"].as_str().unwrap_or("title"),
                        step["message"].as_str().unwrap_or("message"),
                    )
                    .priority_text(step["priority"].as_str().unwrap_or("normal"));
                    request.trigger = NotificationTrigger::from_value(
                        step["trigger"].as_str().unwrap_or("immediate"),
                    )
                    .expect("trigger");
                    request.types = step["types"].as_array().map(|list| {
                        list.iter()
                            .map(|name| kind_of(name.as_str().expect("channel name")))
                            .collect()
                    });
                    request.metadata = step["metadata"].as_object().cloned().unwrap_or_default();
                    request.skip_unavailable = step["skip_unavailable"].as_bool().unwrap_or(false);
                    ids.push(manager.send_notification(request).await);
                }
                json!({"event_ids": ids})
            }
            "advance" => {
                let to = step["to"].as_f64().expect("time") - start;
                tokio::time::sleep_until(origin + Duration::from_secs_f64(to)).await;
                Value::Null
            }
            "status" => json!({
                "status": manager.get_status(),
                "latency": histograms_of(&manager),
            }),
            "config" => {
                let after = manager.update_config(|config| *config = merged(config, &step["set"]));
                json!({"config": serde_json::to_value(&*after).expect("dump settings")})
            }
            "register" => {
                let kind = kind_of(step["type"].as_str().expect("channel"));
                if !step["again"].as_bool().unwrap_or(false) {
                    let provider = Arc::new(Fake::new(kind, &step["script"], &log, &clock, &home));
                    registered.insert(kind, provider);
                }
                let provider = registered.get(&kind).expect("a channel to register again");
                manager
                    .register_provider(kind, Arc::clone(provider) as Arc<dyn NotificationProvider>);
                Value::Null
            }
            "shutdown" => {
                let grace = step["grace"].as_f64().unwrap_or(0.0);
                manager
                    .shutdown(
                        step["wait"].as_bool().unwrap_or(false),
                        Duration::from_secs_f64(grace),
                    )
                    .await;
                Value::Null
            }
            "restart" => {
                manager.restart();
                Value::Null
            }
            "retract" => {
                let timeout = step["timeout"].as_f64().map(Duration::from_secs_f64);
                manager
                    .retract_task(step["task"].as_str().expect("task"), timeout)
                    .await;
                Value::Null
            }
            "wait_retractions" => {
                let timeout = Duration::from_secs_f64(step["timeout"].as_f64().expect("timeout"));
                json!({"done": manager.wait_for_retractions(timeout).await})
            }
            other => panic!("unknown step {other}"),
        };
        let (text, mode) = match fs::read_to_string(&file) {
            Ok(text) => (json!(text), file_mode(&file)),
            Err(_) => (Value::Null, Value::Null),
        };
        let drained: Vec<Value> = std::mem::take(&mut *lock(&log));
        let mut names: Vec<String> = fs::read_dir(directory.path())
            .expect("read the directory")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        out.push(json!({
            "result": result,
            "now": clock.unix_seconds(),
            "log": drained,
            "file": text,
            "file_mode": mode,
            "directory": names,
        }));
    }
    // The manager holds its channels and a channel holds the manager: cut the loop.
    *lock(&home) = None;
    out
}

/// The settings that a `config` step reports: the keys that the recorder wrote.
fn narrowed(got: &mut Value, want: &Value) {
    let (Some(got_config), Some(want_config)) = (
        got["result"]["config"].as_object().cloned(),
        want["result"]["config"].as_object(),
    ) else {
        return;
    };
    let picked: Map<String, Value> = want_config
        .keys()
        .map(|key| {
            (
                key.clone(),
                got_config.get(key).cloned().unwrap_or(Value::Null),
            )
        })
        .collect();
    got["result"]["config"] = Value::Object(picked);
}

#[test]
fn scenarios_run_as_in_python() {
    let data = vectors::load("notify_manager").expect("load vectors");
    let mut replay = Replay::new();
    for spec in cases(&data, "scenarios") {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .start_paused(true)
            .build()
            .expect("paused runtime");
        let got = runtime.block_on(run_steps(spec));
        let want = spec["steps_out"].as_array().expect("recorded steps");
        let name = spec["name"].as_str().expect("name");
        replay.check(
            &format!("{name}: number of steps"),
            &json!(name),
            &json!(got.len()),
            &json!(want.len()),
        );
        for (index, (mut got, want)) in got.into_iter().zip(want).enumerate() {
            narrowed(&mut got, want);
            replay.check(
                &format!("{name}: step {index}"),
                &spec["steps"][index],
                &got,
                want,
            );
        }
    }
    replay.finish("notify_manager scenarios");
}

#[test]
fn rates_are_rounded_as_python_rounds() {
    let data = vectors::load("notify_manager").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "rates") {
        let number = |name: &str| case[name].as_u64().expect("count");
        let got = match case["kind"].as_str().expect("kind") {
            "success_rate" => {
                let stats = ProviderStats {
                    attempts: number("attempts"),
                    success: number("success"),
                    ..ProviderStats::default()
                };
                stats.success_rate().map_or(Value::Null, Value::from)
            }
            "avg_latency_ms" => {
                let stats = ProviderStats {
                    latency_ms_count: number("count"),
                    latency_ms_total: number("total"),
                    ..ProviderStats::default()
                };
                stats.avg_latency_ms().map_or(Value::Null, Value::from)
            }
            "events" => {
                let stats = Stats {
                    events_total: number("total"),
                    events_succeeded: number("succeeded"),
                    events_failed: number("failed"),
                    ..Stats::default()
                };
                let dumped = stats.to_json();
                json!({
                    "events_finalized": dumped["events_finalized"],
                    "events_in_flight": dumped["events_in_flight"],
                    "delivery_success_rate": dumped["delivery_success_rate"],
                })
            }
            other => panic!("unknown kind {other}"),
        };
        replay.check("rates", case, &got, &case["out"]);
    }
    replay.finish("notify_manager rates");
}

#[test]
fn time_stamps_are_written_as_python_writes_them() {
    let data = vectors::load("notify_manager").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "times") {
        let stamp = case["timestamp"].as_f64().expect("timestamp");
        let got = utc_isoformat(stamp).map_or(Value::Null, Value::from);
        replay.check("times", &case["timestamp"], &got, &case["iso"]);
    }
    replay.finish("notify_manager times");
}

#[test]
fn latency_buckets_count_as_python_counts() {
    let data = vectors::load("notify_manager").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "latencies") {
        let mut histogram = LatencyHistogram::default();
        for seconds in case["durations"].as_array().expect("durations") {
            histogram.record(seconds.as_f64().expect("seconds"));
        }
        let snapshot = histogram.snapshot();
        // A channel that has not sent is not in the snapshot of Python, and a duration that
        // is dropped is not a send.
        let got = if snapshot.count == 0 {
            json!({})
        } else {
            json!({"web": snapshot_json(&snapshot)})
        };
        replay.check("latencies", &case["durations"], &got, &case["out"]);
    }
    replay.finish("notify_manager latencies");
}

#[test]
fn old_files_are_read_as_python_reads_them() {
    let data = vectors::load("notify_manager").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "files") {
        let directory = tempfile::tempdir().expect("temp dir");
        if let Some(text) = case["file"].as_str() {
            fs::write(directory.path().join(FILE_NAME), text).expect("write the file");
        }
        let store = InflightStore::new(Some(directory.path()));
        let got = Value::Array(store.load(case["now"].as_f64().expect("now")));
        replay.check("files", &case["name"], &got, &case["events"]);
    }
    replay.finish("notify_manager files");
}
