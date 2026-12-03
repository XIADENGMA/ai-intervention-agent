//! The notification manager: it sends an event through its channels, tries again with what was
//! not delivered, and keeps the counters and the in-flight file. Port of `NotificationManager`.
//!
//! Python runs the sends on a pool of four threads and the retries on `threading.Timer`s. Here a
//! send is a task that first takes one of four permits, and a timer is a task that sleeps. All
//! waits use `tokio::time`, so a test can run a scenario of minutes in no time. The manager is
//! not a singleton: the application owns one and hands out clones of this handle.

use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use futures_util::stream::{FuturesUnordered, StreamExt};
use indexmap::{IndexMap, IndexSet};
use serde_json::{Map, Value, json};
use tokio::sync::{Notify, Semaphore, oneshot};
use tokio::time::Instant;

use super::entropy::{Entropy, SystemEntropy};
use super::inflight::InflightStore;
use super::models::{
    NotificationEvent, NotificationPriority, NotificationTrigger, NotificationType,
};
use super::providers::bark::BarkNotificationProvider;
use super::providers::{NotificationProvider, ProviderError, create_notification_providers};
use super::pyrepr::str_value;
use super::settings::SettingsHandle;
use super::stats::{LatencyHistogram, LatencySnapshot, Stats};
use crate::clock::Clock;
use crate::config::NotificationConfig;

/// The number of sends that run at once: one for each channel.
pub const WORKER_COUNT: usize = NotificationType::ALL.len();

/// How long past the Bark timeout a round of sends may take before the rest is given up on.
const ROUND_TIMEOUT_BUFFER: Duration = Duration::from_secs(5);
/// A retry waits the configured delay plus up to this share of it, so that events that failed
/// together do not all retry at the same moment.
const RETRY_JITTER_RATIO: f64 = 0.5;
/// How many events the queue keeps. The queue is only a record: nothing is taken from it.
const QUEUE_KEEP: usize = 200;
/// How many finished event ids are remembered to count each event once.
const FINALIZED_KEEP: usize = 500;
/// The most characters of an error text that the stats keep.
const ERROR_TEXT_CHARS: usize = 800;

/// The type that a provider error gets when its `send` panics.
const PANIC_TYPE_NAME: &str = "Panic";
/// The type of the error that a failed start of a withdrawal reports in Python.
const RUNTIME_ERROR: &str = "RuntimeError";

/// The channels that take a notification out of the process. The web and sound channels only
/// write into the event, so they count as delivered when nothing else was asked for.
const SENDING_TYPES: [NotificationType; 2] = [NotificationType::Bark, NotificationType::System];

/// Two settings of the Python `NotificationConfig` that the config file does not hold.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ManagerOptions {
    /// How long an event with the `Delayed` trigger waits.
    pub trigger_delay: Duration,
    /// Whether the fallback callback runs when an event is delivered nowhere.
    pub fallback_enabled: bool,
}

impl Default for ManagerOptions {
    fn default() -> Self {
        Self {
            trigger_delay: Duration::from_secs(30),
            fallback_enabled: true,
        }
    }
}

/// A request to send a notification: the arguments of `send_notification`.
#[derive(Debug, Clone)]
pub struct NotificationRequest {
    pub title: String,
    pub message: String,
    pub trigger: NotificationTrigger,
    /// The channels to use. `None` takes them from the settings.
    pub types: Option<Vec<NotificationType>>,
    pub metadata: Map<String, Value>,
    pub priority: NotificationPriority,
    /// Drop the channels that have no provider instead of counting them as failed.
    pub skip_unavailable: bool,
}

impl NotificationRequest {
    /// An immediate notification on the channels that the settings turn on.
    pub fn new(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            message: message.into(),
            trigger: NotificationTrigger::Immediate,
            types: None,
            metadata: Map::new(),
            priority: NotificationPriority::Normal,
            skip_unavailable: false,
        }
    }

    /// Set the priority from its name. A name that is not one gives `normal`.
    pub fn priority_text(mut self, text: &str) -> Self {
        self.priority =
            NotificationPriority::from_value(text).unwrap_or(NotificationPriority::Normal);
        self
    }
}

/// What a callback is told about. The names are the ones that Python registers callbacks under.
#[derive(Debug)]
pub enum Notice<'a> {
    /// A round of sends ended. `success_count` channels delivered.
    Sent {
        event: &'a NotificationEvent,
        success_count: usize,
    },
    /// Some channel did not deliver and another round is queued.
    RetryScheduled { event: &'a NotificationEvent },
    /// The retries are used up and nothing was delivered.
    Fallback { event: &'a NotificationEvent },
}

impl Notice<'_> {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Sent { .. } => "notification_sent",
            Self::RetryScheduled { .. } => "notification_retry_scheduled",
            Self::Fallback { .. } => "notification_fallback",
        }
    }
}

/// A function that runs when the manager reports something. One that panics does not stop the
/// others.
pub type Callback = Arc<dyn Fn(&Notice<'_>) + Send + Sync>;

/// The event that the queue, the timers and the sends share. A channel sees a copy of it.
type SharedEvent = Arc<Mutex<NotificationEvent>>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
struct Queue {
    events: Vec<SharedEvent>,
    inflight_ids: HashSet<String>,
}

#[derive(Default)]
struct Ledger {
    stats: Stats,
    histograms: IndexMap<String, LatencyHistogram>,
    finalized: IndexSet<String>,
}

const QUEUED: u8 = 0;
const RUNNING: u8 = 1;
const CANCELLED: u8 = 2;

/// The four places where sends run. A send that finds none free waits in line.
struct Pool {
    slots: Semaphore,
    jobs: AtomicUsize,
    idle: Notify,
}

impl Pool {
    fn new() -> Self {
        Self {
            slots: Semaphore::new(WORKER_COUNT),
            jobs: AtomicUsize::new(0),
            idle: Notify::new(),
        }
    }

    /// Count a job from the moment it is made, so that a wait for idle cannot miss one that has
    /// been spawned and has not started.
    fn begin(self: &Arc<Self>) -> JobGuard {
        self.jobs.fetch_add(1, Ordering::SeqCst);
        JobGuard(Arc::clone(self))
    }

    async fn wait_idle(&self) {
        loop {
            let notified = self.idle.notified();
            if self.jobs.load(Ordering::SeqCst) == 0 {
                return;
            }
            notified.await;
        }
    }
}

struct JobGuard(Arc<Pool>);

impl Drop for JobGuard {
    fn drop(&mut self) {
        self.0.jobs.fetch_sub(1, Ordering::SeqCst);
        self.0.idle.notify_waiters();
    }
}

struct Inner {
    settings: SettingsHandle,
    clock: Arc<dyn Clock>,
    entropy: Arc<dyn Entropy>,
    options: ManagerOptions,
    providers: Mutex<IndexMap<NotificationType, Arc<dyn NotificationProvider>>>,
    queue: Mutex<Queue>,
    ledger: Mutex<Ledger>,
    callbacks: Mutex<HashMap<String, Vec<Callback>>>,
    /// The timers that have not fired. Dropping a sender cancels its timer.
    timers: Mutex<HashMap<String, oneshot::Sender<()>>>,
    pool: Mutex<Arc<Pool>>,
    shutdown_called: AtomicBool,
    /// Serializes the updates of the settings, as Python's config lock does.
    config_lock: Mutex<()>,
    inflight: InflightStore,
    seen_at_startup: Vec<Value>,
}

/// The manager. Clones are handles to the same manager.
#[derive(Clone)]
pub struct NotificationManager {
    inner: Arc<Inner>,
}

impl NotificationManager {
    /// A manager with the system's randomness and the default options. `inflight_dir` is where
    /// the in-flight file lives, the directory of the config file; `None` turns the file off.
    pub fn new(
        settings: SettingsHandle,
        clock: Arc<dyn Clock>,
        inflight_dir: Option<&Path>,
    ) -> Self {
        Self::with_parts(
            settings,
            clock,
            Arc::new(SystemEntropy),
            ManagerOptions::default(),
            inflight_dir,
        )
    }

    /// A manager with everything given. It reads the in-flight file left by an earlier run, and
    /// makes the Bark channel if the settings turn it on.
    pub fn with_parts(
        settings: SettingsHandle,
        clock: Arc<dyn Clock>,
        entropy: Arc<dyn Entropy>,
        options: ManagerOptions,
        inflight_dir: Option<&Path>,
    ) -> Self {
        let inflight = InflightStore::new(inflight_dir);
        let seen_at_startup = inflight.load(clock.unix_seconds());
        if !seen_at_startup.is_empty() {
            tracing::info!(
                count = seen_at_startup.len(),
                "found notifications that the last run did not finish; they only show in the stats and are not sent again"
            );
        }
        let inner = Arc::new(Inner {
            settings,
            clock,
            entropy,
            options,
            providers: Mutex::new(IndexMap::new()),
            queue: Mutex::new(Queue::default()),
            ledger: Mutex::new(Ledger::default()),
            callbacks: Mutex::new(HashMap::new()),
            timers: Mutex::new(HashMap::new()),
            pool: Mutex::new(Arc::new(Pool::new())),
            shutdown_called: AtomicBool::new(false),
            config_lock: Mutex::new(()),
            inflight,
            seen_at_startup,
        });
        if inner.settings.snapshot().bark_enabled {
            inner.update_bark_provider();
            tracing::info!("the Bark channel is registered from the first settings");
        }
        Self { inner }
    }

    /// The settings that the manager reads. Hand a clone to every channel.
    pub fn settings(&self) -> &SettingsHandle {
        &self.inner.settings
    }

    /// The settings now.
    pub fn config(&self) -> Arc<NotificationConfig> {
        self.inner.settings.snapshot()
    }

    /// Make the channels that the settings turn on and register them. The desktop channel is
    /// made whenever this system can show a notification.
    pub fn initialize_notification_system(&self) {
        let providers = create_notification_providers(&self.inner.settings, &self.inner.clock);
        for (kind, provider) in providers {
            self.register_provider(kind, provider);
        }
        tracing::info!("the notification system is initialized");
    }

    /// Register `provider` for `kind`. One that was there is closed, unless it is the same.
    pub fn register_provider(
        &self,
        kind: NotificationType,
        provider: Arc<dyn NotificationProvider>,
    ) {
        self.inner.register_provider(kind, provider);
    }

    /// Run `callback` each time the manager reports `event_name`.
    pub fn add_callback(&self, event_name: &str, callback: Callback) {
        lock(&self.inner.callbacks)
            .entry(event_name.to_owned())
            .or_default()
            .push(callback);
        tracing::debug!(event_name, "a callback is added");
    }

    /// Send a notification and return the id of its event, or an empty string when nothing was
    /// done: the notifications are off, the manager is shut down, or no channel is left.
    ///
    /// An immediate event is sent before this returns, as Python does in the thread of the
    /// caller. A delayed event waits on a timer.
    pub async fn send_notification(&self, request: NotificationRequest) -> String {
        let inner = &self.inner;
        let config = inner.settings.snapshot();
        if !config.enabled {
            tracing::debug!("notifications are off, nothing is sent");
            return String::new();
        }
        if inner.is_shut_down() {
            tracing::debug!("the manager is shut down, nothing is sent");
            return String::new();
        }

        let created_at = inner.clock.unix_seconds();
        let event_id = format!(
            "notification_{}_{}",
            (created_at * 1000.0) as i64,
            inner.entropy.event_suffix()
        );

        let mut types = request.types.unwrap_or_else(|| {
            let mut types = Vec::new();
            if config.web_enabled {
                types.push(NotificationType::Web);
            }
            if config.sound_enabled && !config.sound_mute {
                types.push(NotificationType::Sound);
            }
            if config.bark_enabled {
                types.push(NotificationType::Bark);
            }
            if config.system_enabled {
                types.push(NotificationType::System);
            }
            types
        });
        if request.skip_unavailable {
            let providers = lock(&inner.providers);
            types.retain(|kind| providers.contains_key(kind));
            drop(providers);
            if !config.system_enabled {
                types.retain(|kind| *kind != NotificationType::System);
            }
        }
        if types.is_empty() {
            tracing::debug!("no channel is available, nothing is sent");
            return String::new();
        }

        let mut event = NotificationEvent::new(
            event_id.clone(),
            request.title,
            request.message,
            request.trigger,
            created_at,
        );
        event.types = types;
        event.metadata = request.metadata;
        event.set_max_retries(&Value::from(config.retry_count));
        event.priority = request.priority;

        {
            let mut ledger = lock(&inner.ledger);
            ledger.stats.events_total += 1;
            ledger.stats.last_event_id = Some(event_id.clone());
            ledger.stats.last_event_at = Some(created_at);
        }

        let event: SharedEvent = Arc::new(Mutex::new(event));
        {
            let mut queue = lock(&inner.queue);
            queue.events.push(Arc::clone(&event));
            if queue.events.len() > QUEUE_KEEP {
                let excess = queue.events.len() - QUEUE_KEEP;
                queue.events.drain(..excess);
            }
        }
        inner.track_inflight(&event_id);
        tracing::debug!(event_id, "the notification event is made");

        match request.trigger {
            NotificationTrigger::Immediate => {
                inner.process_event(event, None, false).await;
            }
            NotificationTrigger::Delayed => {
                if inner.is_shut_down() {
                    tracing::debug!("the manager is shut down, the delayed event is not scheduled");
                    return event_id;
                }
                inner.spawn_timer(
                    event_id.clone(),
                    inner.options.trigger_delay,
                    event,
                    None,
                    false,
                );
            }
            NotificationTrigger::Repeat
            | NotificationTrigger::FeedbackReceived
            | NotificationTrigger::Error => {}
        }
        event_id
    }

    /// Withdraw the Bark push of a finished task.
    ///
    /// Without a `timeout` the Bark channel does it in the background and this returns at once.
    /// With one it is done here, each request waiting at most that long: this is for the exit of
    /// the process. It does nothing when the channel is off or the task has no push. It never
    /// fails.
    pub async fn retract_task(&self, task_id: &str, timeout: Option<Duration>) {
        let provider = lock(&self.inner.providers)
            .get(&NotificationType::Bark)
            .cloned();
        let Some(provider) = provider else {
            return;
        };
        if let Some(timeout) = timeout {
            provider.retract(task_id, Some(timeout)).await;
            return;
        }
        if self.inner.is_shut_down() {
            return;
        }
        if let Err(error) = provider.retract_in_background(task_id) {
            if error.type_name == RUNTIME_ERROR {
                tracing::debug!(%error, "the Bark push is not withdrawn: no thread to do it");
            } else {
                tracing::warn!(task_id, %error, "withdrawing the Bark push failed and is ignored");
            }
        }
    }

    /// Wait for the background withdrawals of the Bark channel, for at most `timeout`. `true`
    /// when none is left, and when there is no Bark channel.
    pub async fn wait_for_retractions(&self, timeout: Duration) -> bool {
        let provider = lock(&self.inner.providers)
            .get(&NotificationType::Bark)
            .cloned();
        match provider {
            Some(provider) => provider.wait_for_retractions(timeout).await,
            None => true,
        }
    }

    /// Stop the manager. It is safe to call twice.
    ///
    /// The timers are cancelled, a send that waits in line is dropped, and every provider is
    /// closed and unregistered. With `wait`, this returns when the sends that run are done.
    /// Otherwise it waits at most `grace` for them, so that a push on its way has a chance to
    /// land before the process ends.
    pub async fn shutdown(&self, wait: bool, grace: Duration) {
        let inner = &self.inner;
        if inner.shutdown_called.swap(true, Ordering::SeqCst) {
            return;
        }
        let timers = std::mem::take(&mut *lock(&inner.timers));
        drop(timers);

        let pool = Arc::clone(&lock(&inner.pool));
        pool.slots.close();
        if wait {
            pool.wait_idle().await;
        } else if !grace.is_zero() && tokio::time::timeout(grace, pool.wait_idle()).await.is_err() {
            tracing::debug!("the sends that run did not end within the grace period");
        }

        let providers: Vec<_> = std::mem::take(&mut *lock(&inner.providers))
            .into_values()
            .collect();
        for provider in providers {
            provider.close();
        }
    }

    /// Open the manager again after `shutdown`. The providers were unregistered by it and are
    /// not back: the caller registers them again.
    pub fn restart(&self) {
        if !self.inner.is_shut_down() {
            return;
        }
        *lock(&self.inner.pool) = Arc::new(Pool::new());
        self.inner.shutdown_called.store(false, Ordering::SeqCst);
    }

    /// Change the settings. `edit` works on a copy, the validators run on the result, and the
    /// Bark channel is made or removed if `bark_enabled` changed. The new settings are
    /// returned; saving them is up to the caller.
    pub fn update_config(
        &self,
        edit: impl FnOnce(&mut NotificationConfig),
    ) -> Arc<NotificationConfig> {
        let _serial = lock(&self.inner.config_lock);
        let before = self.inner.settings.snapshot();
        let mut next = (*before).clone();
        edit(&mut next);
        self.inner.settings.replace(next);
        let after = self.inner.settings.snapshot();
        if before.bark_enabled != after.bark_enabled {
            self.inner.update_bark_provider();
        }
        after
    }

    /// Replace the settings with `config`, as after a read of the config file.
    pub fn apply_config(&self, config: NotificationConfig) -> Arc<NotificationConfig> {
        self.update_config(|current| *current = config)
    }

    /// The state of the manager as `get_status` shows it.
    pub fn get_status(&self) -> Value {
        let inner = &self.inner;
        let (queue_size, inflight_persisted_count) = {
            let queue = lock(&inner.queue);
            (queue.events.len(), queue.inflight_ids.len())
        };
        let stats = lock(&inner.ledger).stats.to_json();
        let providers: Vec<Value> = lock(&inner.providers)
            .keys()
            .map(|kind| Value::from(kind.as_str()))
            .collect();
        let config = inner.settings.snapshot();
        json!({
            "enabled": config.enabled,
            "providers": providers,
            "queue_size": queue_size,
            "config": {
                "web_enabled": config.web_enabled,
                "sound_enabled": config.sound_enabled,
                "bark_enabled": config.bark_enabled,
                "system_enabled": config.system_enabled,
                "macos_native_enabled": config.macos_native_enabled,
                "retry_count": config.retry_count,
                "retry_delay": config.retry_delay,
                "bark_timeout": config.bark_timeout,
            },
            "stats": stats,
            "inflight_persisted_count": inflight_persisted_count,
            "inflight_seen_at_startup": inner.seen_at_startup,
        })
    }

    /// A copy of the latency histogram of each channel that has sent. A channel that never sent
    /// is not in it.
    pub fn get_provider_latency_histograms_snapshot(&self) -> IndexMap<String, LatencySnapshot> {
        lock(&self.inner.ledger)
            .histograms
            .iter()
            .map(|(name, histogram)| (name.clone(), histogram.snapshot()))
            .collect()
    }
}

impl Inner {
    fn is_shut_down(&self) -> bool {
        self.shutdown_called.load(Ordering::SeqCst)
    }

    fn register_provider(&self, kind: NotificationType, provider: Arc<dyn NotificationProvider>) {
        let old = lock(&self.providers).insert(kind, Arc::clone(&provider));
        if let Some(old) = old
            && !Arc::ptr_eq(&old, &provider)
        {
            old.close();
        }
        tracing::debug!(provider = kind.as_str(), "the provider is registered");
    }

    /// Make the Bark channel when `bark_enabled` is on and none is registered, and remove it
    /// when it is off.
    fn update_bark_provider(&self) {
        if self.settings.snapshot().bark_enabled {
            let registered = lock(&self.providers).contains_key(&NotificationType::Bark);
            if !registered {
                let provider =
                    BarkNotificationProvider::new(self.settings.clone(), Arc::clone(&self.clock));
                self.register_provider(NotificationType::Bark, Arc::new(provider));
                tracing::info!("the Bark channel is added");
            }
        } else {
            let removed = lock(&self.providers).shift_remove(&NotificationType::Bark);
            if let Some(removed) = removed {
                removed.close();
                tracing::info!("the Bark channel is removed");
            }
        }
    }

    fn trigger_callbacks(&self, notice: &Notice<'_>) {
        let callbacks: Vec<Callback> = lock(&self.callbacks)
            .get(notice.name())
            .cloned()
            .unwrap_or_default();
        for callback in callbacks {
            if catch_unwind(AssertUnwindSafe(|| callback(notice))).is_err() {
                tracing::error!(event_name = notice.name(), "a callback panicked");
            }
        }
    }

    fn track_inflight(&self, event_id: &str) {
        let mut queue = lock(&self.queue);
        queue.inflight_ids.insert(event_id.to_owned());
        self.persist_inflight(&queue);
    }

    fn untrack_inflight(&self, event_id: &str) {
        let mut queue = lock(&self.queue);
        if !queue.inflight_ids.remove(event_id) {
            return;
        }
        self.persist_inflight(&queue);
    }

    /// Write the events that are in flight and still in the queue. An event that fell out of the
    /// queue stays counted and is no longer written.
    fn persist_inflight(&self, queue: &Queue) {
        if self.inflight.path().is_none() {
            return;
        }
        if queue.inflight_ids.is_empty() {
            self.inflight.clear();
            return;
        }
        let events: Vec<NotificationEvent> = queue
            .events
            .iter()
            .filter_map(|event| {
                let event = lock(event);
                queue
                    .inflight_ids
                    .contains(&event.id)
                    .then(|| event.clone())
            })
            .collect();
        self.inflight.save(&events, self.clock.unix_seconds());
    }

    /// Count the event as done once. A second call for the same id changes nothing.
    fn mark_event_finalized(&self, event: &SharedEvent, succeeded: bool) {
        let id = lock(event).id.clone();
        {
            let mut ledger = lock(&self.ledger);
            if !ledger.finalized.insert(id.clone()) {
                return;
            }
            while ledger.finalized.len() > FINALIZED_KEEP {
                ledger.finalized.shift_remove_index(0);
            }
            if succeeded {
                ledger.stats.events_succeeded += 1;
            } else {
                ledger.stats.events_failed += 1;
            }
        }
        self.untrack_inflight(&id);
    }

    /// Run `process_event` after `delay`, unless the manager shuts down first. Once the timer
    /// has fired it is not cancelled: a round that began finishes, as a Python timer thread does.
    fn spawn_timer(
        self: &Arc<Self>,
        key: String,
        delay: Duration,
        event: SharedEvent,
        types: Option<Vec<NotificationType>>,
        delivered: bool,
    ) {
        let (cancel, cancelled) = oneshot::channel::<()>();
        let inner = Arc::clone(self);
        let task_key = key.clone();
        let mut timers = lock(&self.timers);
        tokio::spawn(async move {
            tokio::select! {
                () = tokio::time::sleep(delay) => {}
                _ = cancelled => return,
            }
            inner.process_event(event, types, delivered).await;
            lock(&inner.timers).remove(&task_key);
        });
        timers.insert(key, cancel);
    }

    /// Queue another round for `types`, after the retry delay and some jitter.
    fn schedule_retry(
        self: &Arc<Self>,
        event: &SharedEvent,
        types: Vec<NotificationType>,
        delivered: bool,
    ) {
        if self.is_shut_down() {
            return;
        }
        let base_delay = self.settings.snapshot().retry_delay.max(0);
        let delay_seconds = if base_delay == 0 {
            0.0
        } else {
            // `random.uniform(0.0, base * ratio)` is `0.0 + (high - 0.0) * random()`.
            let base = base_delay as f64;
            base + base * RETRY_JITTER_RATIO * self.entropy.unit()
        };
        let (id, retry_count) = {
            let event = lock(event);
            (event.id.clone(), event.retry_count())
        };
        let key = format!("{id}__retry_{retry_count}");
        self.spawn_timer(
            key,
            Duration::try_from_secs_f64(delay_seconds).unwrap_or(Duration::ZERO),
            Arc::clone(event),
            Some(types),
            delivered,
        );
    }

    /// Send the event on `types`, or on its own channels, wait for the sends, and then decide:
    /// retry, finish, or fall back.
    fn process_event(
        self: &Arc<Self>,
        event: SharedEvent,
        types: Option<Vec<NotificationType>>,
        delivered: bool,
    ) -> BoxFuture<'static, ()> {
        let inner = Arc::clone(self);
        Box::pin(async move { inner.run_event(event, types, delivered).await })
    }

    async fn run_event(
        self: Arc<Self>,
        event: SharedEvent,
        types: Option<Vec<NotificationType>>,
        delivered: bool,
    ) {
        let (event_id, event_types) = {
            let event = lock(&event);
            (event.id.clone(), event.types.clone())
        };
        if self.is_shut_down() {
            tracing::debug!(event_id, "the manager is shut down, the event is skipped");
            return;
        }
        let targets = types.unwrap_or_else(|| event_types.clone());
        tracing::debug!(event_id, "the event is processed");
        lock(&self.ledger).stats.attempts_total += 1;
        if targets.is_empty() {
            tracing::debug!(event_id, "the event names no channel, it is skipped");
            return;
        }

        let pool = Arc::clone(&lock(&self.pool));
        let mut jobs: Vec<Arc<AtomicU8>> = Vec::with_capacity(targets.len());
        let mut pending: FuturesUnordered<BoxFuture<'static, (usize, Option<bool>)>> =
            FuturesUnordered::new();
        for (index, kind) in targets.iter().copied().enumerate() {
            // `executor.submit` raises once Python has shut the pool down, and the event is
            // skipped without a word. A send spawned into a closed pool gets no answer, so
            // without this check the round would wait for its deadline. `shutdown` sets the flag
            // before it closes the pool, so a closed pool is always a shutdown.
            if pool.slots.is_closed() {
                tracing::debug!(
                    event_id,
                    submitted = index,
                    targets = targets.len(),
                    "a send cannot be queued after the shutdown, the event is skipped"
                );
                return;
            }
            let (state, answer) = self.submit(&pool, kind, &event);
            jobs.push(state);
            pending.push(Box::pin(async move { (index, answer.await.ok()) }));
        }

        // The validators already keep the timeout at 1 or more. Python has the same floor, and a
        // test cannot tell it from the validators, so it stays only for parity.
        let bark_timeout = u64::try_from(self.settings.snapshot().bark_timeout.max(1)).unwrap_or(1);
        let deadline = Instant::now() + Duration::from_secs(bark_timeout) + ROUND_TIMEOUT_BUFFER;
        let total = jobs.len();
        let mut finished = vec![false; total];
        let mut completed_count = 0;
        let mut success_count = 0;
        let mut sent_types: Vec<NotificationType> = Vec::new();
        let mut timed_out = false;
        while completed_count < total {
            match tokio::time::timeout_at(deadline, pending.next()).await {
                Ok(Some((index, answer))) => {
                    finished[index] = true;
                    completed_count += 1;
                    match answer {
                        Some(true) => {
                            success_count += 1;
                            sent_types.push(targets[index]);
                        }
                        Some(false) => {}
                        None => tracing::warn!(
                            provider = targets[index].as_str(),
                            "the send was cancelled before it ended"
                        ),
                    }
                }
                Ok(None) => break,
                Err(_) => {
                    timed_out = true;
                    break;
                }
            }
        }
        if timed_out {
            tracing::warn!(
                event_id,
                completed = completed_count,
                total,
                "part of the sends timed out"
            );
            for (index, state) in jobs.iter().enumerate() {
                if finished[index] {
                    continue;
                }
                let cancelled = state
                    .compare_exchange(QUEUED, CANCELLED, Ordering::SeqCst, Ordering::SeqCst)
                    .is_ok();
                if cancelled {
                    tracing::debug!(
                        provider = targets[index].as_str(),
                        "a queued send is cancelled"
                    );
                } else {
                    tracing::debug!(
                        provider = targets[index].as_str(),
                        "a send runs on and cannot be cancelled"
                    );
                }
            }
        }
        drop(pending);

        let snapshot = lock(&event).clone();
        self.trigger_callbacks(&Notice::Sent {
            event: &snapshot,
            success_count,
        });

        let deciding = deciding_types(&event_types);
        let delivered = delivered || deciding.iter().any(|kind| sent_types.contains(kind));
        let unsent: Vec<NotificationType> = targets
            .iter()
            .copied()
            .filter(|kind| deciding.contains(kind) && !sent_types.contains(kind))
            .collect();

        let (retry_count, max_retries) = {
            let event = lock(&event);
            (event.retry_count(), event.max_retries())
        };
        if !unsent.is_empty() && retry_count < max_retries {
            let retry_count = {
                let mut event = lock(&event);
                let next = event.retry_count() + 1;
                event.set_retry_count(&Value::from(next));
                event.retry_count()
            };
            lock(&self.ledger).stats.retries_scheduled += 1;
            tracing::warn!(
                event_id,
                unsent = %unsent.iter().map(|kind| kind.as_str()).collect::<Vec<_>>().join(", "),
                retry = format!("{retry_count}/{max_retries}"),
                "some channels did not deliver, a retry is scheduled"
            );
            self.schedule_retry(&event, unsent, delivered);
            let snapshot = lock(&event).clone();
            self.trigger_callbacks(&Notice::RetryScheduled { event: &snapshot });
            return;
        }

        self.mark_event_finalized(&event, delivered);
        if delivered {
            tracing::info!(
                event_id,
                success = success_count,
                total,
                "the notification is done"
            );
            if !unsent.is_empty() {
                tracing::warn!(
                    event_id,
                    unsent = %unsent.iter().map(|kind| kind.as_str()).collect::<Vec<_>>().join(", "),
                    "some channels did not deliver after the retries"
                );
            }
        } else if self.options.fallback_enabled {
            tracing::warn!(event_id, "every channel failed, the fallback runs");
            self.handle_fallback(&event);
        }
    }

    /// Tell the callbacks that the retries are used up and nothing that decides was delivered.
    fn handle_fallback(&self, event: &SharedEvent) {
        let snapshot = lock(event).clone();
        tracing::info!(event_id = %snapshot.id, "the fallback is handled");
        self.trigger_callbacks(&Notice::Fallback { event: &snapshot });
    }

    /// Start one send. It waits for a free place, and does not start if it is cancelled while it
    /// waits. The receiver gets the answer. A send that `shutdown` drops while it waits gives no
    /// answer at all, and the receiver is only closed when the round is over.
    fn submit(
        self: &Arc<Self>,
        pool: &Arc<Pool>,
        kind: NotificationType,
        event: &SharedEvent,
    ) -> (Arc<AtomicU8>, oneshot::Receiver<bool>) {
        let state = Arc::new(AtomicU8::new(QUEUED));
        let (mut sender, receiver) = oneshot::channel();
        let guard = pool.begin();
        let inner = Arc::clone(self);
        let pool = Arc::clone(pool);
        let event = Arc::clone(event);
        let task_state = Arc::clone(&state);
        tokio::spawn(async move {
            let Ok(permit) = pool.slots.acquire().await else {
                // Python cancels the future of the pool and `as_completed` is never told, so the
                // round waits for the deadline. The place in the pool is free at once.
                drop(guard);
                sender.closed().await;
                return;
            };
            let _guard = guard;
            if task_state
                .compare_exchange(QUEUED, RUNNING, Ordering::SeqCst, Ordering::SeqCst)
                .is_err()
            {
                return;
            }
            let answer = inner.send_single(kind, &event).await;
            drop(permit);
            let _ = sender.send(answer);
        });
        tracing::debug!(provider = kind.as_str(), "a send is queued");
        (state, receiver)
    }

    /// Call the provider of `kind` for `event` and record the result in the stats. A provider
    /// that is missing, fails or panics counts as a failure; none of them stops the others.
    async fn send_single(&self, kind: NotificationType, event: &SharedEvent) -> bool {
        let name = kind.as_str();
        let provider = lock(&self.providers).get(&kind).cloned();
        let Some(provider) = provider else {
            tracing::debug!(provider = name, "no provider is registered");
            let at = self.clock.unix_seconds();
            lock(&self.ledger).stats.provider(name).record_missing(at);
            return false;
        };
        lock(&self.ledger).stats.provider(name).record_attempt();

        let started_at = self.clock.unix_seconds();
        let snapshot = lock(event).clone();
        let answer = AssertUnwindSafe(provider.send(&snapshot))
            .catch_unwind()
            .await
            .unwrap_or_else(|panic| {
                Err(ProviderError {
                    type_name: PANIC_TYPE_NAME.to_owned(),
                    message: panic_message(panic.as_ref()),
                })
            });
        match answer {
            Ok(delivery) => {
                {
                    let mut event = lock(event);
                    for (key, value) in delivery.metadata {
                        event.metadata.insert(key, value);
                    }
                }
                let completed_at = self.clock.unix_seconds();
                let latency_ms = (((completed_at - started_at) * 1000.0) as i64).max(0) as u64;
                let last_error = if delivery.ok {
                    None
                } else {
                    bark_error_text(kind, event)
                };
                let mut ledger = lock(&self.ledger);
                ledger.stats.provider(name).record_answer(
                    delivery.ok,
                    latency_ms,
                    completed_at,
                    last_error,
                );
                ledger
                    .histograms
                    .entry(name.to_owned())
                    .or_default()
                    .record(latency_ms as f64 / 1000.0);
                delivery.ok
            }
            Err(error) => {
                tracing::error!(provider = name, %error, "the send failed");
                let at = self.clock.unix_seconds();
                let text: String = error.to_string().chars().take(ERROR_TEXT_CHARS).collect();
                lock(&self.ledger)
                    .stats
                    .provider(name)
                    .record_failure(at, Some(text));
                false
            }
        }
    }
}

/// The channels that decide whether an event was delivered: Bark and the desktop. Only when the
/// event asks for neither do the other channels decide.
fn deciding_types(types: &[NotificationType]) -> Vec<NotificationType> {
    let sending: Vec<NotificationType> = types
        .iter()
        .copied()
        .filter(|kind| SENDING_TYPES.contains(kind))
        .collect();
    if sending.is_empty() {
        types.to_vec()
    } else {
        sending
    }
}

/// What the Bark channel left in `metadata.bark_error`, as text, for the stats of a failed send.
fn bark_error_text(kind: NotificationType, event: &SharedEvent) -> Option<String> {
    if kind != NotificationType::Bark {
        return None;
    }
    let event = lock(event);
    let error = event
        .metadata
        .get("bark_error")
        .filter(|value| !value.is_null())?;
    Some(str_value(error).chars().take(ERROR_TEXT_CHARS).collect())
}

fn panic_message(panic: &(dyn std::any::Any + Send)) -> String {
    if let Some(text) = panic.downcast_ref::<&str>() {
        (*text).to_owned()
    } else if let Some(text) = panic.downcast_ref::<String>() {
        text.clone()
    } else {
        "the provider panicked".to_owned()
    }
}
