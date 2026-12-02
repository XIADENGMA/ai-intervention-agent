//! The live link of the page: the task poll, the task stream and the group of tabs, as one
//! machine without clocks or I/O.
//!
//! The page calls [`LiveSync::handle`] with the time and one [`Input`]: a timer that fired, an
//! event of the stream, a message of another tab, a change of visibility. It gets back the
//! [`Effect`]s to carry out: start or stop a timer, open or close the stream, post a message,
//! read the task list, show the status. Nothing here waits.
//!
//! The rules follow the old page line by line, so the quirks stay: a timer handle stays set after
//! the timer has fired and is only cleared by the next call that clears it, a poll that fails
//! while the page is being hidden starts polling again, and a reconnect timer never clears
//! itself. Each of them is visible in the recorded traces.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::backoff::{
    self, HEALTH_CHECK_MS, POLL_SSE_FALLBACK_MS, ReconnectBackoff, SseStatus,
    health_check_reconnects, health_check_restarts_polling, poll_delay_after_read,
    poll_delay_when_idle,
};
use crate::leader::{
    CHANNEL_NAME, Contest, ELECTION_DELAY_MS, Incoming, Kind, LEADER_GONE_ELECTION_MS,
    LEADER_HEARTBEAT_MS, Post, WATCHDOG_MS, contest, election_delay_ms, leader_is_fresh,
    leader_is_lost,
};
use crate::sse_events::{
    READ_AFTER_OPEN, StreamEvent, echo_window_is_open, events_url, extend_echo_window,
    merge_last_event_id,
};

/// Why the page reads the task list. The reason decides whether a hidden page reads at all, and
/// what a read that was held back by a task switch does later.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReadReason {
    /// The poll timer.
    #[serde(rename = "poll")]
    Poll,
    /// The reader asked for it.
    #[serde(rename = "manual")]
    Manual,
    /// A `task_changed` event.
    #[serde(rename = "sse")]
    Sse,
    /// A `gap_warning` event.
    #[serde(rename = "sse-gap")]
    SseGap,
    /// A stream has just opened, or a tab joined a group whose leader's stream is open.
    #[serde(rename = "sse-open")]
    SseOpen,
    /// A task switch is over and a read was held back during it.
    #[serde(rename = "switch-settled")]
    SwitchSettled,
    /// A task could not be activated, so the list is read to learn the truth.
    #[serde(rename = "activate-failed")]
    ActivateFailed,
}

impl ReadReason {
    /// A read that the stream asked for goes on in a hidden page: the stream is the only way a
    /// page in the background hears of a new task.
    pub const fn is_stream_driven(self) -> bool {
        matches!(self, Self::Sse | Self::SseGap | Self::SseOpen)
    }
}

/// The timers of the machine. A timer that the page keeps by name has at most one live instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimerKind {
    /// The next task list poll.
    Poll,
    /// The 30 s look at the page (an interval).
    HealthCheck,
    /// The next try to open the stream.
    Reconnect,
    /// A list read that waits so that a burst of events costs one read.
    Debounce,
    /// The end of the wait for a leader to speak.
    Election,
    /// The 2.5 s look at the leader (an interval).
    Watchdog,
    /// The 2 s word of the leader (an interval).
    Heartbeat,
}

/// Page events that the machine asks the page to listen for, once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PageEvent {
    VisibilityChange,
    BeforeUnload,
    Online,
    PageShow,
}

/// What the browser offers for sharing the stream between tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChannelSupport {
    /// A channel can be opened.
    Works,
    /// There is no channel API: every tab holds its own stream.
    None,
    /// The API exists and refuses to open (a private mode, a sandbox): same as none.
    Broken,
}

/// What the machine needs to know about the page when it starts.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct LiveConfig {
    /// The id of this tab on the channel: `"tab-"`, the time in base 36, `"-"`, and 8 random
    /// characters. The lower id leads.
    pub client_id: String,
    /// Whether the page is in the background now.
    pub hidden: bool,
    /// Whether the browser has `EventSource` at all.
    pub event_source: bool,
    pub channel: ChannelSupport,
}

/// One thing that happened to the page.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Input {
    /// The page starts or restarts the poll and the stream.
    StartPolling,
    /// The page stops the poll, and the stream unless `keep_sse`.
    StopPolling {
        #[serde(default)]
        keep_sse: bool,
    },
    StartHealthCheck,
    StopHealthCheck,
    /// The reader asked for a new list.
    RefreshTasksList,
    /// A list read that an effect asked for has ended. `random` is a number in `[0, 1)` for the
    /// jitter of the next poll after a read that failed.
    ReadDone {
        reason: ReadReason,
        ok: bool,
        #[serde(default)]
        random: Option<f64>,
    },
    /// A timer that an effect set has fired.
    Timer {
        timer: TimerKind,
    },
    /// The stream of that id has opened.
    SseOpen {
        source: u32,
    },
    /// The stream of that id delivered an event.
    SseEvent {
        source: u32,
        name: String,
        #[serde(default)]
        data: String,
        #[serde(default)]
        last_event_id: String,
    },
    /// The stream of that id failed.
    SseError {
        source: u32,
    },
    /// A message of another tab arrived on the channel, as it was posted.
    ChannelMessage {
        message: Value,
    },
    /// The page was hidden or shown.
    Visibility {
        hidden: bool,
    },
    BeforeUnload,
    Online,
    PageShow {
        #[serde(default)]
        persisted: bool,
    },
    /// The first task list has been applied.
    SnapshotLoaded,
    /// The page saved the config itself and expects the echo of it. `ms` is the length of the
    /// window, or none for the standard 5 s.
    SuppressConfigEcho {
        #[serde(default)]
        ms: Option<f64>,
    },
}

/// One thing for the page to do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Effect {
    /// Start a timer. It fires once, or again and again when `repeat` is set.
    SetTimer {
        timer: TimerKind,
        delay_ms: u64,
        repeat: bool,
    },
    /// Stop a timer. The timer may have fired already.
    ClearTimer {
        timer: TimerKind,
    },
    /// Open a stream at `url` and give it this id. The page listens for the four events.
    OpenSource {
        source: u32,
        url: String,
    },
    CloseSource {
        source: u32,
    },
    /// Join the channel.
    OpenChannel {
        name: String,
    },
    CloseChannel,
    /// Send a message to the other tabs.
    Post {
        message: Post,
    },
    /// Show the state of the stream.
    Status {
        state: SseStatus,
    },
    /// Read the task list for this reason, unless the page is hidden and the reason is not
    /// stream driven, or a task switch is going on.
    ReadTasks {
        reason: ReadReason,
    },
    /// Cancel the list read that is in flight, if there is one.
    AbortRead,
    /// Listen for this event of the page and send it back as an input.
    Listen {
        event: PageEvent,
    },
    /// Show the toast for a changed config file. The text is
    /// [`config_changed_hint`](crate::sse_events::config_changed_hint) of the language lookup and
    /// `data`.
    ConfigChanged {
        data: String,
    },
}

/// Which timer names are set. A fired timer stays set until the call that clears it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct TimerHandles {
    pub poll: bool,
    pub health_check: bool,
    pub reconnect: bool,
    pub debounce: bool,
    pub election: bool,
    pub watchdog: bool,
    pub heartbeat: bool,
}

/// The part of the state that a test or a debug view may want to see.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LiveState {
    pub sse_connected: bool,
    pub source: Option<u32>,
    pub reconnect_delay_ms: u64,
    pub opened_at_ms: i64,
    pub poll_backoff_ms: u64,
    pub timers: TimerHandles,
    pub channel: bool,
    pub is_leader: bool,
    pub leader_id: Option<String>,
    pub leader_seen_at_ms: i64,
    pub last_event_id: Option<String>,
    pub listeners_installed: bool,
    pub snapshot_loaded: bool,
}

#[derive(Debug, Clone, Copy)]
struct Stream {
    id: u32,
    /// Whether this tab holds the stream for the group and passes events on.
    shared: bool,
}

/// The machine. Create one per page.
#[derive(Debug)]
pub struct LiveSync {
    config: LiveConfig,
    hidden: bool,
    now_ms: i64,
    out: Vec<Effect>,

    source: Option<Stream>,
    streams_opened: u32,
    sse_connected: bool,
    reconnect: ReconnectBackoff,
    /// Whether the reconnect timer that is set reopens the stream as the leader's.
    reconnect_shared: bool,
    last_event_id: Option<String>,
    debounce_reason: ReadReason,

    poll_backoff_ms: u64,
    timers: TimerHandles,
    listeners_installed: bool,
    snapshot_loaded: bool,
    echo_until_ms: f64,

    channel: bool,
    leader_id: Option<String>,
    leader_seen_at_ms: i64,
    is_leader: bool,
}

impl LiveSync {
    pub fn new(config: LiveConfig) -> Self {
        Self {
            hidden: config.hidden,
            config,
            now_ms: 0,
            out: Vec::new(),
            source: None,
            streams_opened: 0,
            sse_connected: false,
            reconnect: ReconnectBackoff::new(),
            reconnect_shared: false,
            last_event_id: None,
            debounce_reason: ReadReason::Sse,
            poll_backoff_ms: backoff::POLL_BASE_MS,
            timers: TimerHandles::default(),
            listeners_installed: false,
            snapshot_loaded: false,
            echo_until_ms: 0.0,
            channel: false,
            leader_id: None,
            leader_seen_at_ms: 0,
            is_leader: false,
        }
    }

    pub fn state(&self) -> LiveState {
        LiveState {
            sse_connected: self.sse_connected,
            source: self.source.map(|stream| stream.id),
            reconnect_delay_ms: self.reconnect.delay_ms(),
            opened_at_ms: self.reconnect.opened_at_ms(),
            poll_backoff_ms: self.poll_backoff_ms,
            timers: self.timers,
            channel: self.channel,
            is_leader: self.is_leader,
            leader_id: self.leader_id.clone(),
            leader_seen_at_ms: self.leader_seen_at_ms,
            last_event_id: self.last_event_id.clone(),
            listeners_installed: self.listeners_installed,
            snapshot_loaded: self.snapshot_loaded,
        }
    }

    /// Apply one input at `now_ms` (milliseconds since 1970, from the wall clock, as the page
    /// reads it) and return what to do.
    pub fn handle(&mut self, now_ms: i64, input: Input) -> Vec<Effect> {
        self.now_ms = now_ms;
        self.out.clear();
        match input {
            Input::StartPolling => self.start_polling(),
            Input::StopPolling { keep_sse } => self.stop_polling(keep_sse),
            Input::StartHealthCheck => self.start_health_check(),
            Input::StopHealthCheck => self.stop_health_check(),
            Input::RefreshTasksList => self.emit(Effect::ReadTasks {
                reason: ReadReason::Manual,
            }),
            Input::ReadDone { reason, ok, random } => self.read_done(reason, ok, random),
            Input::Timer { timer } => self.timer_fired(timer),
            Input::SseOpen { source } => self.stream_opened(source),
            Input::SseEvent {
                source,
                name,
                data,
                last_event_id,
            } => self.stream_event(source, &name, &data, &last_event_id),
            Input::SseError { source } => self.stream_failed(source),
            Input::ChannelMessage { message } => self.channel_message(&message),
            Input::Visibility { hidden } => {
                self.hidden = hidden;
                if self.listeners_installed {
                    if hidden {
                        self.stop_polling(true);
                        self.stop_health_check();
                    } else {
                        self.start_polling();
                        self.start_health_check();
                    }
                }
            }
            Input::BeforeUnload => {
                if self.listeners_installed {
                    self.stop_polling(false);
                    self.stop_health_check();
                }
            }
            Input::Online => {
                if self.listeners_installed {
                    self.start_polling();
                    self.start_health_check();
                }
            }
            Input::PageShow { persisted } => {
                if self.listeners_installed && persisted {
                    self.start_polling();
                    self.start_health_check();
                }
            }
            Input::SnapshotLoaded => self.snapshot_loaded = true,
            Input::SuppressConfigEcho { ms } => {
                self.echo_until_ms = extend_echo_window(self.echo_until_ms, self.now_ms, ms);
            }
        }
        std::mem::take(&mut self.out)
    }

    fn emit(&mut self, effect: Effect) {
        self.out.push(effect);
    }

    fn set_timer(&mut self, timer: TimerKind, delay_ms: u64, repeat: bool) {
        self.emit(Effect::SetTimer {
            timer,
            delay_ms,
            repeat,
        });
    }

    fn clear_timer(&mut self, timer: TimerKind) {
        self.emit(Effect::ClearTimer { timer });
    }

    fn status(&mut self, state: SseStatus) {
        self.emit(Effect::Status { state });
    }

    fn post(&mut self, kind: Kind, build: impl FnOnce(Post) -> Post) {
        if !self.channel {
            return;
        }
        let base = Post::new(
            kind,
            &self.config.client_id,
            self.now_ms,
            self.last_event_id.as_deref(),
        );
        self.emit(Effect::Post {
            message: build(base),
        });
    }

    fn broadcast_leader(&mut self) {
        let own = self.config.client_id.clone();
        self.post(Kind::Leader, |post| post.with_leader(&own));
    }

    fn merge_last_event_id(&mut self, incoming: &str) {
        self.last_event_id = merge_last_event_id(self.last_event_id.as_deref(), incoming);
    }

    // The poll.

    fn schedule_next_poll(&mut self, delay_ms: u64) {
        if self.timers.poll {
            self.clear_timer(TimerKind::Poll);
        }
        self.timers.poll = true;
        self.set_timer(TimerKind::Poll, delay_ms, false);
    }

    /// Bring the poll forward when it is set, after the stream state changed.
    fn restart_poll_at(&mut self, delay_ms: u64) {
        if self.timers.poll {
            self.clear_timer(TimerKind::Poll);
            self.schedule_next_poll(delay_ms);
        }
    }

    fn start_polling(&mut self) {
        if self.hidden {
            // A page that starts in the background still listens. Polling waits until it is shown.
            if self.source.is_none() && !self.channel && !self.timers.reconnect {
                self.connect_sse();
            }
        } else {
            self.stop_polling(false);
            self.connect_sse();
            self.poll_backoff_ms = poll_delay_when_idle(self.sse_connected);
            self.schedule_next_poll(0);
        }
        if !self.listeners_installed {
            self.listeners_installed = true;
            for event in [
                PageEvent::VisibilityChange,
                PageEvent::BeforeUnload,
                PageEvent::Online,
                PageEvent::PageShow,
            ] {
                self.emit(Effect::Listen { event });
            }
        }
    }

    fn stop_polling(&mut self, keep_sse: bool) {
        if self.timers.poll {
            self.timers.poll = false;
            self.clear_timer(TimerKind::Poll);
        }
        self.emit(Effect::AbortRead);
        if !keep_sse {
            self.disconnect_sse();
        }
    }

    fn start_health_check(&mut self) {
        if self.timers.health_check {
            return;
        }
        self.timers.health_check = true;
        self.set_timer(TimerKind::HealthCheck, HEALTH_CHECK_MS, true);
    }

    fn stop_health_check(&mut self) {
        if self.timers.health_check {
            self.timers.health_check = false;
            self.clear_timer(TimerKind::HealthCheck);
        }
    }

    fn health_check(&mut self) {
        if health_check_restarts_polling(self.hidden, self.timers.poll) {
            self.start_polling();
        }
        if health_check_reconnects(self.hidden, self.sse_connected, self.timers.reconnect) {
            self.connect_sse();
        }
    }

    fn read_done(&mut self, reason: ReadReason, ok: bool, random: Option<f64>) {
        match reason {
            ReadReason::Poll => {
                self.poll_backoff_ms = poll_delay_after_read(
                    ok,
                    self.sse_connected,
                    self.poll_backoff_ms,
                    random.unwrap_or(0.0),
                );
                self.schedule_next_poll(self.poll_backoff_ms);
            }
            ReadReason::Manual => {
                if ok {
                    self.poll_backoff_ms = backoff::POLL_BASE_MS;
                }
                if !self.timers.poll && !self.hidden {
                    self.start_polling();
                }
            }
            ReadReason::Sse
            | ReadReason::SseGap
            | ReadReason::SseOpen
            | ReadReason::SwitchSettled
            | ReadReason::ActivateFailed => {}
        }
    }

    fn schedule_read(&mut self, reason: ReadReason, delay_ms: u64) {
        if self.timers.debounce {
            self.clear_timer(TimerKind::Debounce);
        }
        if self.hidden {
            // A timer in a hidden page is slowed down by the browser, so the read is made now.
            self.emit(Effect::ReadTasks { reason });
            return;
        }
        self.timers.debounce = true;
        self.debounce_reason = reason;
        self.set_timer(TimerKind::Debounce, delay_ms, false);
    }

    // The stream.

    fn connect_sse(&mut self) {
        if !self.config.event_source {
            return;
        }
        match self.config.channel {
            ChannelSupport::None => self.connect_direct(false),
            ChannelSupport::Works | ChannelSupport::Broken => self.connect_shared(),
        }
    }

    fn connect_shared(&mut self) {
        if self.channel {
            self.post(Kind::Hello, |post| post);
            self.schedule_election(ELECTION_DELAY_MS);
            self.start_watchdog();
            return;
        }
        if self.config.channel == ChannelSupport::Broken {
            self.connect_direct(false);
            return;
        }
        self.channel = true;
        self.emit(Effect::OpenChannel {
            name: CHANNEL_NAME.to_owned(),
        });
        self.post(Kind::Hello, |post| post);
        self.schedule_election(ELECTION_DELAY_MS);
        self.start_watchdog();
    }

    fn connect_direct(&mut self, shared: bool) {
        if !self.config.event_source {
            return;
        }
        if let Some(old) = self.source.take() {
            self.emit(Effect::CloseSource { source: old.id });
            self.reconnect.forget_open();
        }
        self.streams_opened += 1;
        let id = self.streams_opened;
        let url = events_url(self.last_event_id.as_deref());
        self.emit(Effect::OpenSource { source: id, url });
        self.source = Some(Stream { id, shared });
    }

    fn close_source(&mut self) {
        if let Some(old) = self.source.take() {
            self.emit(Effect::CloseSource { source: old.id });
        }
        self.reconnect.forget_open();
    }

    fn current_stream(&self, source: u32) -> Option<Stream> {
        self.source.filter(|stream| stream.id == source)
    }

    fn stream_opened(&mut self, source: u32) {
        let Some(stream) = self.current_stream(source) else {
            return;
        };
        self.sse_connected = true;
        self.reconnect.opened(self.now_ms);
        self.poll_backoff_ms = POLL_SSE_FALLBACK_MS;
        self.restart_poll_at(POLL_SSE_FALLBACK_MS);
        self.status(SseStatus::Connected);
        if stream.shared {
            let own = self.config.client_id.clone();
            self.post(Kind::Open, |post| post.with_leader(&own));
        }
        self.schedule_read(READ_AFTER_OPEN.reason, READ_AFTER_OPEN.delay_ms);
    }

    fn stream_event(&mut self, source: u32, name: &str, data: &str, last_event_id: &str) {
        let Some(stream) = self.current_stream(source) else {
            return;
        };
        let Some(event) = StreamEvent::from_name(name) else {
            return;
        };
        match event {
            StreamEvent::TaskChanged => {
                if !last_event_id.is_empty() {
                    self.last_event_id = Some(last_event_id.to_owned());
                }
            }
            StreamEvent::ConfigChanged => {
                if echo_window_is_open(self.echo_until_ms, self.now_ms) {
                    return;
                }
                self.emit(Effect::ConfigChanged {
                    data: data.to_owned(),
                });
            }
            StreamEvent::GapWarning | StreamEvent::Heartbeat => {}
        }
        if let Some(read) = event.planned_read() {
            self.schedule_read(read.reason, read.delay_ms);
        }
        if stream.shared {
            self.post(Kind::Event, |post| {
                let post = post.with_event(event.name(), data);
                if event == StreamEvent::TaskChanged {
                    post.with_event_last_event_id(last_event_id)
                } else {
                    post
                }
            });
        }
    }

    fn stream_failed(&mut self, source: u32) {
        let Some(stream) = self.current_stream(source) else {
            return;
        };
        self.sse_connected = false;
        let retry = self.reconnect.dropped(self.now_ms);
        self.close_source();
        self.poll_backoff_ms = backoff::POLL_BASE_MS;
        self.restart_poll_at(0);
        if self.timers.reconnect {
            self.clear_timer(TimerKind::Reconnect);
        }
        self.timers.reconnect = true;
        self.reconnect_shared = stream.shared;
        self.set_timer(TimerKind::Reconnect, retry.delay_ms, false);
        if stream.shared {
            self.post(Kind::Error, |post| post.with_reconnect_in(retry.delay_ms));
        }
        self.status(retry.status);
    }

    fn disconnect_sse(&mut self) {
        if self.timers.reconnect {
            self.timers.reconnect = false;
            self.clear_timer(TimerKind::Reconnect);
        }
        if self.timers.debounce {
            self.timers.debounce = false;
            self.clear_timer(TimerKind::Debounce);
        }
        if self.timers.election {
            self.timers.election = false;
            self.clear_timer(TimerKind::Election);
        }
        if self.timers.watchdog {
            self.timers.watchdog = false;
            self.clear_timer(TimerKind::Watchdog);
        }
        if self.timers.heartbeat {
            self.timers.heartbeat = false;
            self.clear_timer(TimerKind::Heartbeat);
        }
        if self.is_leader {
            let own = self.config.client_id.clone();
            self.post(Kind::LeaderGone, |post| post.with_leader(&own));
        }
        self.is_leader = false;
        self.leader_id = None;
        self.leader_seen_at_ms = 0;
        if self.channel {
            self.emit(Effect::CloseChannel);
            self.channel = false;
        }
        self.close_source();
        self.sse_connected = false;
        self.status(SseStatus::Connected);
    }

    // The group of tabs.

    fn mark_shared_connected(&mut self) {
        self.sse_connected = true;
        self.reconnect.reset_delay();
        self.poll_backoff_ms = POLL_SSE_FALLBACK_MS;
        self.restart_poll_at(POLL_SSE_FALLBACK_MS);
        self.status(SseStatus::Connected);
    }

    /// A request for 0 ms waits the standard time, see [`election_delay_ms`].
    fn schedule_election(&mut self, requested_ms: u64) {
        if self.timers.election {
            self.clear_timer(TimerKind::Election);
        }
        self.timers.election = true;
        self.set_timer(TimerKind::Election, election_delay_ms(requested_ms), false);
    }

    fn start_watchdog(&mut self) {
        if self.timers.watchdog {
            self.clear_timer(TimerKind::Watchdog);
        }
        self.timers.watchdog = true;
        self.set_timer(TimerKind::Watchdog, WATCHDOG_MS, true);
    }

    fn become_leader(&mut self) {
        if !self.channel {
            self.connect_direct(false);
            return;
        }
        self.is_leader = true;
        self.leader_id = Some(self.config.client_id.clone());
        self.leader_seen_at_ms = self.now_ms;
        self.broadcast_leader();
        if self.timers.heartbeat {
            self.clear_timer(TimerKind::Heartbeat);
        }
        self.timers.heartbeat = true;
        self.set_timer(TimerKind::Heartbeat, LEADER_HEARTBEAT_MS, true);
        self.connect_direct(true);
    }

    fn step_down(&mut self, leader_id: &str) {
        self.is_leader = false;
        if !leader_id.is_empty() {
            self.leader_id = Some(leader_id.to_owned());
        }
        self.leader_seen_at_ms = self.now_ms;
        if self.timers.heartbeat {
            self.timers.heartbeat = false;
            self.clear_timer(TimerKind::Heartbeat);
        }
        self.close_source();
        self.mark_shared_connected();
    }

    fn channel_message(&mut self, message: &Value) {
        if !self.channel {
            return;
        }
        let Some(incoming) = Incoming::parse(message, &self.config.client_id) else {
            return;
        };
        match incoming.kind {
            Some(Kind::Hello) => {
                self.merge_last_event_id(&incoming.last_event_id);
                if self.is_leader {
                    self.broadcast_leader();
                }
            }
            Some(kind @ (Kind::Leader | Kind::Open)) => {
                self.leader_spoke(&incoming);
                // The leader's stream has just opened: the moment to read the list again. Its
                // heartbeat comes every few seconds and must not cause a read.
                if kind == Kind::Open && !self.is_leader {
                    self.schedule_read(READ_AFTER_OPEN.reason, READ_AFTER_OPEN.delay_ms);
                }
            }
            Some(Kind::LeaderGone) => {
                let gone = incoming.named_leader_id.as_str();
                if gone.is_empty() || self.leader_id.as_deref() == Some(gone) {
                    self.leader_id = None;
                    self.leader_seen_at_ms = 0;
                    self.sse_connected = false;
                    self.status(SseStatus::Reconnecting);
                    self.schedule_election(LEADER_GONE_ELECTION_MS);
                }
            }
            Some(Kind::Event) => self.leader_passed_on(&incoming),
            Some(Kind::Error) => {
                if !self.is_leader {
                    self.sse_connected = false;
                    self.poll_backoff_ms = backoff::POLL_BASE_MS;
                    self.status(SseStatus::Reconnecting);
                    self.restart_poll_at(0);
                }
            }
            None => {}
        }
    }

    fn leader_spoke(&mut self, incoming: &Incoming) {
        let leader_id = incoming.leader_id.as_str();
        if leader_id.is_empty() || leader_id == self.config.client_id {
            return;
        }
        self.merge_last_event_id(&incoming.last_event_id);
        if self.is_leader {
            match contest(leader_id, &self.config.client_id) {
                Contest::StepDown => self.step_down(leader_id),
                Contest::Defend => self.broadcast_leader(),
            }
            return;
        }
        let joining = self.leader_id.as_deref() != Some(leader_id);
        self.leader_id = Some(leader_id.to_owned());
        self.leader_seen_at_ms = self.now_ms;
        self.mark_shared_connected();
        // A hidden page does not poll. One that joins a group before it has read any list reads
        // it once now, because the leader's stream only carries what happens from here on.
        if joining && !self.snapshot_loaded && self.hidden {
            self.schedule_read(READ_AFTER_OPEN.reason, READ_AFTER_OPEN.delay_ms);
        }
    }

    fn leader_passed_on(&mut self, incoming: &Incoming) {
        if self.is_leader {
            return;
        }
        self.leader_seen_at_ms = self.now_ms;
        let event = StreamEvent::from_name(&incoming.event_type);
        match event {
            Some(StreamEvent::TaskChanged) => {
                self.merge_last_event_id(&incoming.event_last_event_id);
            }
            Some(StreamEvent::ConfigChanged) => {
                if !echo_window_is_open(self.echo_until_ms, self.now_ms) {
                    self.emit(Effect::ConfigChanged {
                        data: incoming.data.clone(),
                    });
                }
            }
            Some(StreamEvent::GapWarning | StreamEvent::Heartbeat) | None => {}
        }
        if let Some(read) = event.and_then(StreamEvent::planned_read) {
            self.schedule_read(read.reason, read.delay_ms);
        }
    }

    // Timers.

    fn timer_fired(&mut self, timer: TimerKind) {
        match timer {
            TimerKind::Poll => self.emit(Effect::ReadTasks {
                reason: ReadReason::Poll,
            }),
            TimerKind::HealthCheck => self.health_check(),
            TimerKind::Reconnect => {
                if self.reconnect_shared && !self.is_leader {
                    return;
                }
                self.connect_direct(self.reconnect_shared);
            }
            TimerKind::Debounce => {
                self.timers.debounce = false;
                self.emit(Effect::ReadTasks {
                    reason: self.debounce_reason,
                });
            }
            TimerKind::Election => {
                self.timers.election = false;
                if !self.channel {
                    return;
                }
                if leader_is_fresh(
                    self.leader_id.as_deref(),
                    self.leader_seen_at_ms,
                    self.now_ms,
                ) {
                    return;
                }
                self.become_leader();
            }
            TimerKind::Watchdog => {
                if !self.channel || self.is_leader {
                    return;
                }
                if leader_is_lost(
                    self.leader_id.as_deref(),
                    self.leader_seen_at_ms,
                    self.now_ms,
                ) {
                    self.leader_id = None;
                    self.leader_seen_at_ms = 0;
                    self.sse_connected = false;
                    self.status(SseStatus::Reconnecting);
                    self.schedule_election(0);
                }
            }
            TimerKind::Heartbeat => {
                if self.is_leader {
                    self.broadcast_leader();
                }
            }
        }
    }
}
