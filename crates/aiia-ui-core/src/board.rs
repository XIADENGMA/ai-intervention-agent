//! The task board of the page: what happens to the countdowns, the tabs and the notices when a task
//! list arrives, when the second hand moves, when a reader types, and when a task is switched.
//!
//! This is `fetchAndApplyTasks` and `updateTasksList` of `multi_task.js` with the clock, the
//! network, the storage and the page taken out. The page calls [`Board::handle`] with the time and
//! one [`Input`], and carries out the [`Effect`]s that come back, in order. The effects name the
//! calls that the old page made: start a timer, read the list, draw a ring, show a notice, store a
//! text, load the details of a task.
//!
//! Two machines share the page. [`LiveSync`](crate::live::LiveSync) decides when to read the list.
//! This one reads it and applies it. Its `ReadFinished` effect is the `ok` that `LiveSync` wants as
//! `ReadDone`, and its `SnapshotLoaded` effect is the input of the same name.
//!
//! A read of the list has a ticket. The page sends the request of `FetchTasks`, stops it after
//! [`READ_TIMEOUT_MS`] if nothing came, and answers with `ReadAnswered` under the same ticket. A read
//! that was aborted by this machine (`AbortRead`) is finished at once and its late answer is
//! ignored.

use std::collections::{BTreeMap, VecDeque};

use aiia_types::{ExtendResult, Task, TaskDetailResponse, TaskStatus, TasksResponse};
use serde::{Deserialize, Serialize};

use crate::countdown::{CountdownState, Countdowns, Facts};
use crate::js;
use crate::live::ReadReason;
use crate::options_display;
use crate::task_diff::{
    self, Countdown, OFFLINE_RECOVERY_MARK_KEY, SEEN_TASK_IDS_KEY, new_task_summary,
};

/// A read of the list that has had no answer after this many milliseconds is stopped
/// (`TASKS_POLL_TIMEOUT_MS`).
pub const READ_TIMEOUT_MS: u32 = 6000;
/// A burst of new tasks is announced once, this long after the last of them.
pub const NEW_TASK_HINT_MS: u32 = 150;
/// The length of a countdown for a task that comes without one, in seconds.
pub const DEFAULT_COUNTDOWN_S: f64 = 240.0;
/// After a sign-in ended, the page reloads itself at most once in this many milliseconds.
pub const SIGN_IN_RELOAD_GAP_MS: f64 = 30_000.0;
/// After a sign-in ended, the page says so at most once in this many milliseconds.
pub const SIGN_IN_NOTICE_GAP_MS: f64 = 60_000.0;
/// The session storage key that keeps the time of the last reload over the reload itself.
pub const SIGN_IN_RELOAD_MARK_KEY: &str = "aiia.signInReloadAt";
/// A task list from a live service ends the "service stopped" card only after this many
/// milliseconds. The instance that was just told to stop may still answer for a moment.
pub const CLOSED_CARD_GRACE_MS: i64 = 5000;

/// `noteServiceAnswered` of `app.js`: whether a list that came at `now_ms` may end the card that was
/// shown at `closed_at_ms`. A clock that went backwards must not hold the card up for good, so a
/// time before the card lets it go too.
pub fn closed_card_may_leave(closed_at_ms: i64, now_ms: i64) -> bool {
    !(0..CLOSED_CARD_GRACE_MS).contains(&(now_ms - closed_at_ms))
}

/// The timers of the board. Each name has at most one live handle, except `ReadAgain` and
/// `DeepLink`, which are one-shot timers that queue up in the order they were set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Timer {
    /// The one shared ticker of the countdowns. It repeats every second.
    Ticker,
    /// The end of the 150 ms wait that gathers new tasks into one notice.
    NewTaskHint,
    /// A task switch that a link asked for, run right after the list was applied.
    DeepLink,
    /// A list read that was thrown away because a switch went by, made again at once.
    ReadAgain,
}

/// What the page knows about itself when the list arrives.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
pub struct PageFacts {
    /// The page shows the "no tasks" view.
    #[serde(default)]
    pub showing_no_content: bool,
    /// The page shows the view of a task.
    #[serde(default)]
    pub showing_content: bool,
}

/// What the session storage held when the list arrived. `None` is a key that is not there, or a
/// storage that cannot be read.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct StorageFacts {
    #[serde(default)]
    pub offline_mark: Option<String>,
    #[serde(default)]
    pub seen_ids: Option<String>,
}

/// How a read of the list ended.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReadResult {
    /// Nothing usable came: the request was stopped, the network failed, the status was not a
    /// success, or the body was not JSON.
    Failed,
    /// The server answered 401. `typed_input` says that the page holds something that a reload
    /// would lose. `reload_mark` is what the session storage kept of the last reload.
    SignedOut {
        #[serde(default)]
        typed_input: bool,
        #[serde(default)]
        reload_mark: Option<String>,
    },
    /// A body that is JSON.
    Body {
        body: TasksResponse,
        #[serde(default)]
        page: PageFacts,
        #[serde(default)]
        storage: StorageFacts,
    },
}

/// One thing that happened to the page.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Input {
    /// The page was asked to read the list (`fetchAndApplyTasks(reason)`), for instance by a
    /// `ReadTasks` effect of [`LiveSync`](crate::live::LiveSync).
    ReadTasks { reason: ReadReason },
    /// The request of a `FetchTasks` effect has ended.
    ReadAnswered { ticket: u64, result: ReadResult },
    /// The poll was stopped: the read in flight is aborted.
    AbortRead,
    /// A timer that an effect set has fired.
    Timer { timer: Timer },
    /// The page was hidden or shown.
    Visibility { hidden: bool },
    /// A key was pressed in the answer box of the task on screen.
    Typed,
    /// The request of an `Extend` effect has ended. `body` is none when no JSON came.
    ExtendAnswered {
        task_id: String,
        ok: bool,
        #[serde(default)]
        body: Option<ExtendResult>,
    },
    /// The countdown of a task ends because the answer was accepted.
    ClearCountdown { task_id: String },
    /// The request of a `LoadDetails` effect has ended. `response` is none when no JSON came.
    DetailsLoaded {
        task_id: String,
        #[serde(default)]
        response: Option<Box<TaskDetailResponse>>,
    },
    /// The reader switched to a task: the lock opens and the task becomes the active one.
    SwitchBegan { task_id: String },
    /// The lock of the switch is over. A read that it held back is made now.
    SwitchSettled,
}

/// One thing for the page to do.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Effect {
    /// Start a timer. It fires once, or again and again when `repeat` is set.
    SetTimer {
        timer: Timer,
        delay_ms: u32,
        repeat: bool,
    },
    /// Stop a timer. The timer may have fired already.
    ClearTimer {
        timer: Timer,
    },
    /// Read `/api/tasks` without a cache. Stop the request after [`READ_TIMEOUT_MS`]. Answer with
    /// `ReadAnswered` under this ticket.
    FetchTasks {
        ticket: u64,
    },
    /// Abort the request of that ticket.
    AbortRead {
        ticket: u64,
    },
    /// The read has ended. `ok` is true when a list was applied. Give it to
    /// [`LiveSync`](crate::live::LiveSync) as `ReadDone`.
    ReadFinished {
        reason: ReadReason,
        ok: bool,
    },
    /// The first list has been applied. Give `SnapshotLoaded` to `LiveSync`.
    SnapshotLoaded,
    /// A live service has answered (`noteServiceAnswered`). If the page shows the "service stopped"
    /// card, [`closed_card_may_leave`] says whether this answer ends it.
    ServiceAnswered,
    /// Write the remaining seconds into the ring and the number of a task, and the dash offset of
    /// its circle. A task without a ring on screen is left alone.
    Draw {
        task_id: String,
        remaining: f64,
        offset: f64,
    },
    /// Ask the server for 60 more seconds for a task that somebody is typing in. Answer with
    /// `ExtendAnswered`.
    Extend {
        task_id: String,
    },
    /// The countdown of a task has ended: send the answer that
    /// [`auto_answer`](crate::countdown::auto_answer) chooses.
    AutoSubmit {
        task_id: String,
    },
    /// Tell the reader about new tasks (`showNewTaskNotification(count, undefined, summary)`).
    Notify {
        count: u32,
        summary: String,
    },
    /// The same, but after the notification settings have been applied, for at most
    /// [`NOTIFICATION_SETTINGS_WAIT_MS`](crate::task_diff::NOTIFICATION_SETTINGS_WAIT_MS).
    NotifyAfterSettings {
        count: u32,
        summary: String,
    },
    /// Write a text to the session storage.
    Store {
        key: &'static str,
        value: String,
    },
    /// Remove a key from the session storage.
    Unstore {
        key: &'static str,
    },
    /// Offer back what was typed for tasks that closed (`rememberUnsentText`). Not sent when both
    /// lists are empty.
    RememberUnsent {
        removed: Vec<String>,
        completed: Vec<String>,
    },
    /// Drop what the composer saved for a task (its text, ticks, options and images). The countdown
    /// and the deadline of the task are gone already.
    ForgetTask {
        task_id: String,
    },
    /// The task on screen changed: park the form of `from` and load the form of `to`.
    ActiveChanged {
        from: Option<String>,
        to: Option<String>,
    },
    /// Show the options that were remembered for the active task.
    ShowRememberedOptions,
    /// Colour the rings of the old and the new active task.
    RecolorRings {
        from: Option<String>,
        to: Option<String>,
    },
    ShowContentPage,
    ShowNoContentPage,
    /// Build or update the tab bar. Read the tasks and the countdowns from the board.
    RenderTabs,
    /// Read `/api/tasks/{id}`. Answer with `DetailsLoaded`.
    LoadDetails {
        task_id: String,
    },
    /// A link asked for this task: switch to it.
    SwitchTask {
        task_id: String,
    },
    /// Keep the options of a task as its details gave them (`rememberTaskOptionSet`).
    RememberOptions {
        task_id: String,
        options: Vec<String>,
        defaults: Vec<bool>,
    },
    /// Show the prompt, the options and the placeholder of the task whose details came.
    ShowDetails {
        task_id: String,
    },
    /// Give the input focus to the answer box if a request for it is waiting.
    ApplyPendingFocus,
    /// The sign-in is over and nothing would be lost: reload the page.
    Reload,
    /// The sign-in is over: tell the reader (`status.signInEnded`).
    ShowSignInEnded,
}

/// What the page needs to know at the start.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct BoardConfig {
    /// Whether the page is in the background now.
    #[serde(default)]
    pub hidden: bool,
    /// The task id that the link of the page names, or empty.
    #[serde(default)]
    pub deep_link: String,
}

/// The read that a switch held back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Held {
    None,
    /// A read that came from the stream: it is made as an `sse` read.
    Sse,
    /// A read of any other kind.
    SwitchSettled,
}

impl Held {
    fn text(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Sse => "sse",
            Self::SwitchSettled => "switch-settled",
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Read {
    reason: ReadReason,
    /// The count of switches when the read began.
    switch_seq: u64,
}

/// The part of the state that a test or a debug view may want to see.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BoardState {
    pub hidden: bool,
    pub active: Option<String>,
    pub snapshot_loaded: bool,
    /// The ids of the tasks in list order, as JSON text.
    pub tasks: String,
    #[serde(flatten)]
    pub countdown: CountdownState,
    pub pending_new_tasks: u32,
    pub pending_summary: String,
    pub hint_timer: bool,
    pub deep_link: String,
    pub last_details: Option<String>,
    pub switching: bool,
    pub switch_seq: u64,
    pub held_read: &'static str,
    pub read_in_flight: bool,
    pub sign_in_reload_at_ms: f64,
    pub sign_in_notice_at_ms: f64,
}

/// The machine. Create one per page.
#[derive(Debug)]
pub struct Board {
    hidden: bool,
    now_ms: i64,
    out: Vec<Effect>,
    after: Vec<Effect>,

    tasks: Vec<Task>,
    active: Option<String>,
    snapshot_loaded: bool,
    countdowns: Countdowns,

    next_ticket: u64,
    reads: BTreeMap<u64, Read>,
    /// The ticket of the read that `tasksPollAbortController` stands for.
    current: Option<u64>,
    read_again: VecDeque<ReadReason>,

    switching: bool,
    switch_seq: u64,
    held: Held,

    pending_new: u32,
    pending_summary: String,
    hint_timer: bool,
    deep_link: String,
    deep_links: VecDeque<String>,
    last_details: Option<String>,

    sign_in_reload_at_ms: f64,
    sign_in_notice_at_ms: f64,
}

impl Board {
    pub fn new(config: BoardConfig) -> Self {
        Self {
            hidden: config.hidden,
            now_ms: 0,
            out: Vec::new(),
            after: Vec::new(),
            tasks: Vec::new(),
            active: None,
            snapshot_loaded: false,
            countdowns: Countdowns::new(),
            next_ticket: 0,
            reads: BTreeMap::new(),
            current: None,
            read_again: VecDeque::new(),
            switching: false,
            switch_seq: 0,
            held: Held::None,
            pending_new: 0,
            pending_summary: String::new(),
            hint_timer: false,
            deep_link: config.deep_link,
            deep_links: VecDeque::new(),
            last_details: None,
            sign_in_reload_at_ms: 0.0,
            sign_in_notice_at_ms: 0.0,
        }
    }

    pub fn state(&self) -> BoardState {
        let ids: Vec<&str> = self
            .tasks
            .iter()
            .map(|task| task.task_id.as_str())
            .collect();
        BoardState {
            hidden: self.hidden,
            active: self.active.clone(),
            snapshot_loaded: self.snapshot_loaded,
            tasks: serde_json::to_string(&ids).unwrap_or_else(|_| "[]".to_owned()),
            countdown: self.countdowns.state(),
            pending_new_tasks: self.pending_new,
            pending_summary: self.pending_summary.clone(),
            hint_timer: self.hint_timer,
            deep_link: self.deep_link.clone(),
            last_details: self.last_details.clone(),
            switching: self.switching,
            switch_seq: self.switch_seq,
            held_read: self.held.text(),
            read_in_flight: self.current.is_some(),
            sign_in_reload_at_ms: self.sign_in_reload_at_ms,
            sign_in_notice_at_ms: self.sign_in_notice_at_ms,
        }
    }

    /// The tasks of the last list that was applied.
    pub fn tasks(&self) -> &[Task] {
        &self.tasks
    }

    /// The id of the task on screen.
    pub fn active_task_id(&self) -> Option<&str> {
        self.active.as_deref()
    }

    /// What the page keeps for the countdown of a task, for the tab of that task. The entry stays
    /// after its countdown ended, until the task goes or a new list starts it again.
    pub fn countdown_view(&self, task_id: &str) -> Option<Countdown> {
        self.countdowns.entry(task_id).map(|entry| Countdown {
            remaining: entry.remaining,
            timeout: entry.timeout,
        })
    }

    /// Whether a task switch holds the lock.
    pub fn is_switching(&self) -> bool {
        self.switching
    }

    /// The server's clock minus the page's, in seconds (`window.serverTimeOffset`). It is zero
    /// until a list has said what time the server reads.
    pub fn server_offset_s(&self) -> f64 {
        self.countdowns.offset_s()
    }

    /// Apply one input at `now_ms` (milliseconds since 1970, from the wall clock, as the page reads
    /// it) and return what to do.
    pub fn handle(&mut self, now_ms: i64, input: Input) -> Vec<Effect> {
        self.now_ms = now_ms;
        self.out.clear();
        self.after.clear();
        match input {
            Input::ReadTasks { reason } => self.read(reason),
            Input::ReadAnswered { ticket, result } => self.read_answered(ticket, result),
            Input::AbortRead => self.abort_current(),
            Input::Timer { timer } => self.timer(timer),
            Input::Visibility { hidden } => {
                self.hidden = hidden;
                self.countdowns.redraw_all(hidden, &mut self.out);
            }
            Input::Typed => self.countdowns.typed(now_ms, self.active.as_deref()),
            Input::ExtendAnswered { task_id, ok, body } => {
                self.countdowns
                    .extend_done(now_ms, &task_id, ok, body.as_ref(), &mut self.tasks);
            }
            Input::ClearCountdown { task_id } => self.countdowns.clear(&task_id, &mut self.out),
            Input::DetailsLoaded { task_id, response } => self.details_loaded(&task_id, response),
            Input::SwitchBegan { task_id } => {
                self.switching = true;
                self.switch_seq += 1;
                self.set_active(Some(task_id));
            }
            Input::SwitchSettled => {
                self.switching = false;
                let held = std::mem::replace(&mut self.held, Held::None);
                match held {
                    Held::None => {}
                    Held::Sse => self.read(ReadReason::Sse),
                    Held::SwitchSettled => self.read(ReadReason::SwitchSettled),
                }
            }
        }
        let mut effects = std::mem::take(&mut self.out);
        effects.append(&mut self.after);
        effects
    }

    fn timer(&mut self, timer: Timer) {
        match timer {
            Timer::Ticker => {
                let facts = Facts {
                    now_ms: self.now_ms,
                    hidden: self.hidden,
                    active: self.active.as_deref(),
                    tasks: &self.tasks,
                };
                self.countdowns.tick_all(&facts, &mut self.out);
            }
            Timer::NewTaskHint => {
                if self.pending_new > 0 {
                    self.out.push(Effect::Notify {
                        count: self.pending_new,
                        summary: self.pending_summary.clone(),
                    });
                    self.pending_new = 0;
                    self.pending_summary.clear();
                }
                self.hint_timer = false;
            }
            Timer::DeepLink => {
                if let Some(task_id) = self.deep_links.pop_front() {
                    self.out.push(Effect::SwitchTask { task_id });
                }
            }
            Timer::ReadAgain => {
                if let Some(reason) = self.read_again.pop_front() {
                    self.read(reason);
                }
            }
        }
    }

    // ---- reading the list ------------------------------------------------------------------

    /// `holdTaskListReadUntilSwitchSettles`.
    fn hold(&mut self, reason: ReadReason) {
        if reason.is_stream_driven() {
            self.held = Held::Sse;
        } else if self.held == Held::None {
            self.held = Held::SwitchSettled;
        }
    }

    fn finish(&mut self, reason: ReadReason, ok: bool) {
        self.out.push(Effect::ReadFinished { reason, ok });
    }

    /// The start of `fetchAndApplyTasks`.
    fn read(&mut self, reason: ReadReason) {
        if self.hidden && !reason.is_stream_driven() {
            self.finish(reason, false);
            return;
        }
        if self.switching {
            self.hold(reason);
            self.finish(reason, false);
            return;
        }
        if let Some(previous) = self.current {
            self.out.push(Effect::AbortRead { ticket: previous });
            self.end_aborted(previous);
        }
        self.next_ticket += 1;
        let ticket = self.next_ticket;
        self.current = Some(ticket);
        self.reads.insert(
            ticket,
            Read {
                reason,
                switch_seq: self.switch_seq,
            },
        );
        self.out.push(Effect::FetchTasks { ticket });
    }

    /// A read that was aborted ends with `false` after the code that aborted it has run on.
    fn end_aborted(&mut self, ticket: u64) {
        if let Some(read) = self.reads.remove(&ticket) {
            self.after.push(Effect::ReadFinished {
                reason: read.reason,
                ok: false,
            });
        }
    }

    /// `stopTasksPolling`: abort the read in flight, if any.
    fn abort_current(&mut self) {
        if let Some(ticket) = self.current.take() {
            self.out.push(Effect::AbortRead { ticket });
            self.end_aborted(ticket);
        }
    }

    fn read_answered(&mut self, ticket: u64, result: ReadResult) {
        let Some(read) = self.reads.remove(&ticket) else {
            return;
        };
        let ok = self.apply_answer(read, result);
        if self.current == Some(ticket) {
            self.current = None;
        }
        self.finish(read.reason, ok);
    }

    fn apply_answer(&mut self, read: Read, result: ReadResult) -> bool {
        match result {
            ReadResult::Failed => false,
            ReadResult::SignedOut {
                typed_input,
                reload_mark,
            } => {
                self.sign_in_ended(typed_input, reload_mark.as_deref());
                false
            }
            ReadResult::Body {
                body,
                page,
                storage,
            } => {
                if self.switching || read.switch_seq != self.switch_seq {
                    if self.switching {
                        self.hold(read.reason);
                    } else {
                        self.read_again.push_back(read.reason);
                        self.out.push(Effect::SetTimer {
                            timer: Timer::ReadAgain,
                            delay_ms: 0,
                            repeat: false,
                        });
                    }
                    return false;
                }
                if !body.success {
                    return false;
                }
                self.out.push(Effect::ServiceAnswered);
                self.countdowns
                    .note_server_time(body.server_time, self.now_ms);
                // An answer that says success and carries no list would make the old page stop in
                // the middle of applying it. It counts as a failed read here.
                let Some(tasks) = body.tasks else {
                    return false;
                };
                self.countdowns.apply_list_fields(&tasks, &mut self.out);
                self.update_tasks_list(tasks, &page, &storage);
                true
            }
        }
    }

    // ---- the sign-in guard -----------------------------------------------------------------

    /// `noteSignInEnded`.
    fn sign_in_ended(&mut self, typed_input: bool, reload_mark: Option<&str>) {
        let now = self.now_ms as f64;
        if !typed_input && self.sign_in_reload_allowed(now, reload_mark) {
            self.sign_in_reload_at_ms = now;
            self.out.push(Effect::Store {
                key: SIGN_IN_RELOAD_MARK_KEY,
                value: js::number_to_string(now),
            });
            self.out.push(Effect::Reload);
            return;
        }
        if within_gap(self.sign_in_notice_at_ms, now, SIGN_IN_NOTICE_GAP_MS) {
            return;
        }
        self.sign_in_notice_at_ms = now;
        self.out.push(Effect::ShowSignInEnded);
    }

    fn sign_in_reload_allowed(&self, now: f64, stored: Option<&str>) -> bool {
        let mut last = self.sign_in_reload_at_ms;
        // `Number(null)` is 0, and a storage that cannot be read holds nothing either.
        let stored = stored.map_or(0.0, js::string_to_number);
        if stored.is_finite() && stored > last {
            last = stored;
        }
        !within_gap(last, now, SIGN_IN_RELOAD_GAP_MS)
    }

    // ---- applying the list -----------------------------------------------------------------

    /// `setActiveTaskId`.
    fn set_active(&mut self, next: Option<String>) {
        let next = next.filter(|id| !id.is_empty());
        if next != self.active {
            self.out.push(Effect::ActiveChanged {
                from: self.active.clone(),
                to: next.clone(),
            });
        }
        self.active = next;
    }

    /// `_consumeOfflineRecoveryMark`.
    fn consume_offline_mark(&mut self, storage: &StorageFacts) -> bool {
        let Some(raw) = storage.offline_mark.as_deref() else {
            return false;
        };
        self.out.push(Effect::Unstore {
            key: OFFLINE_RECOVERY_MARK_KEY,
        });
        task_diff::offline_mark_is_fresh(raw, self.now_ms as f64)
    }

    fn update_tasks_list(&mut self, tasks: Vec<Task>, page: &PageFacts, storage: &StorageFacts) {
        let previous = std::mem::take(&mut self.tasks);
        let diff = task_diff::list_diff(&previous, &tasks);
        let is_initial = !self.snapshot_loaded;
        let announce_initial = is_initial && self.consume_offline_mark(storage);

        let seen = if announce_initial {
            task_diff::parse_seen_ids(storage.seen_ids.as_deref())
        } else {
            None
        };
        let announced = task_diff::announced(&diff.added, seen.as_ref());
        self.out.push(Effect::Store {
            key: SEEN_TASK_IDS_KEY,
            value: task_diff::seen_ids_text(&tasks),
        });

        if !diff.added.is_empty() {
            if (!is_initial || announce_initial) && !announced.is_empty() {
                let count = announced.len() as u32;
                let summary = if announced.len() == 1 {
                    new_task_summary(announced[0]).to_owned()
                } else {
                    String::new()
                };
                if announce_initial {
                    self.out
                        .push(Effect::NotifyAfterSettings { count, summary });
                } else if self.active.is_some() && !self.hidden {
                    self.pending_new += count;
                    self.pending_summary = if self.pending_new == 1 {
                        summary
                    } else {
                        String::new()
                    };
                    if self.hint_timer {
                        self.out.push(Effect::ClearTimer {
                            timer: Timer::NewTaskHint,
                        });
                    }
                    self.hint_timer = true;
                    self.out.push(Effect::SetTimer {
                        timer: Timer::NewTaskHint,
                        delay_ms: NEW_TASK_HINT_MS,
                        repeat: false,
                    });
                } else {
                    self.out.push(Effect::Notify { count, summary });
                }
            }
            for task in &diff.added {
                self.start_for_added(task);
            }
        }

        let refresh = task_diff::refresh_state(&tasks, self.active.as_deref());
        let removed: Vec<String> = diff.removed_ids.iter().map(|id| (*id).to_owned()).collect();
        let completed: Vec<String> = refresh
            .completed_ids
            .iter()
            .map(|id| (*id).to_owned())
            .collect();
        let has_active_tasks = refresh.has_active_tasks;
        let server_active_id = refresh.server_active.map(|task| task.task_id.clone());
        let next_active = refresh.next_active_id.map(str::to_owned);
        if !removed.is_empty() || !completed.is_empty() {
            self.out.push(Effect::RememberUnsent {
                removed: removed.clone(),
                completed: completed.clone(),
            });
        }
        for task_id in removed.iter().chain(completed.iter()) {
            self.forget_task(task_id);
        }

        self.tasks = tasks;
        if !self.snapshot_loaded {
            self.snapshot_loaded = true;
            self.out.push(Effect::SnapshotLoaded);
        }

        self.ensure_countdowns();

        let old_active = self.active.clone();
        let active_changed = next_active != old_active;
        if active_changed {
            self.set_active(next_active);
            if self.active.is_some() && old_active.is_some() {
                self.out.push(Effect::ShowRememberedOptions);
            }
            self.out.push(Effect::RecolorRings {
                from: old_active,
                to: self.active.clone(),
            });
        }

        if has_active_tasks && page.showing_no_content {
            self.out.push(Effect::ShowContentPage);
        } else if !has_active_tasks && page.showing_content {
            self.out.push(Effect::ShowNoContentPage);
        }

        self.out.push(Effect::RenderTabs);

        if self.switching {
            return;
        }
        if self.try_deep_link() {
            return;
        }
        if let Some(active) = self.active.clone()
            && (active_changed
                || self.last_details.as_deref() != Some(active.as_str())
                || server_active_id.as_deref() == Some(active.as_str()))
        {
            self.out.push(Effect::LoadDetails { task_id: active });
        }
    }

    /// The countdown of a task that was not in the list before.
    fn start_for_added(&mut self, task: &Task) {
        let disabled = task
            .auto_resubmit_timeout
            .is_some_and(|timeout| timeout <= 0);
        if task.status == TaskStatus::Completed
            || self.countdowns.contains(&task.task_id)
            || disabled
        {
            return;
        }
        let remaining = task
            .remaining_time
            .or(task.auto_resubmit_timeout)
            .map_or(DEFAULT_COUNTDOWN_S, |seconds| seconds as f64);
        let total = task
            .auto_resubmit_timeout
            .filter(|timeout| *timeout != 0)
            .map_or(DEFAULT_COUNTDOWN_S, |timeout| timeout as f64);
        self.countdowns
            .start(&task.task_id, remaining, Some(total), &mut self.out);
    }

    /// The loop of `updateTasksList` that starts, ends or re-checks the countdown of every task.
    fn ensure_countdowns(&mut self) {
        for task in &self.tasks {
            if task.status == TaskStatus::Completed {
                continue;
            }
            let total = task
                .auto_resubmit_timeout
                .map_or(DEFAULT_COUNTDOWN_S, |timeout| timeout as f64);
            let id = task.task_id.as_str();
            if total <= 0.0 {
                if self.countdowns.contains(id) {
                    self.countdowns.clear(id, &mut self.out);
                }
                continue;
            }
            if self.countdowns.is_running(id) {
                continue;
            }
            // A countdown that ended is looked at again at every list: the answer that failed is
            // sent again, and a deadline that moved starts the countdown again.
            let remaining = task.remaining_time.map_or(total, |seconds| seconds as f64);
            if remaining <= 0.0 {
                self.countdowns.auto_submit(self.now_ms, id, &mut self.out);
            } else {
                self.countdowns
                    .start(id, remaining, Some(total), &mut self.out);
            }
        }
    }

    /// `clearTaskLocalState`.
    fn forget_task(&mut self, task_id: &str) {
        if task_id.is_empty() {
            return;
        }
        self.countdowns.forget_task(task_id, &mut self.out);
        self.out.push(Effect::ForgetTask {
            task_id: task_id.to_owned(),
        });
    }

    /// `tryApplyDeepLinkedTask`.
    fn try_deep_link(&mut self) -> bool {
        if self.deep_link.is_empty() || self.tasks.is_empty() {
            return false;
        }
        let wanted = self.deep_link.as_str();
        if !self
            .tasks
            .iter()
            .any(|task| task.task_id == wanted && task_diff::is_open(task))
        {
            return false;
        }
        let target = std::mem::take(&mut self.deep_link);
        if self.active.as_deref() == Some(target.as_str()) {
            self.out.push(Effect::LoadDetails { task_id: target });
            return true;
        }
        self.deep_links.push_back(target);
        self.out.push(Effect::SetTimer {
            timer: Timer::DeepLink,
            delay_ms: 0,
            repeat: false,
        });
        true
    }

    // ---- the details of a task -------------------------------------------------------------

    /// What `loadTaskDetails` does after the answer came.
    fn details_loaded(&mut self, task_id: &str, response: Option<Box<TaskDetailResponse>>) {
        let Some(response) = response else {
            return;
        };
        // The option boxes own the rule of `rememberTaskOptionSet`. The effect is pushed only when
        // they will keep the set, so the board has no second copy of the rule.
        if response.success
            && let Some(task) = response.task.as_ref()
            && options_display::remembers(task_id, &self.tasks)
        {
            self.out.push(Effect::RememberOptions {
                task_id: task_id.to_owned(),
                options: task.predefined_options.clone().unwrap_or_default(),
                defaults: task.predefined_options_defaults.clone().unwrap_or_default(),
            });
        }
        if self.active.as_deref() != Some(task_id) {
            return;
        }
        if !response.success {
            return;
        }
        // A success without a task would make the old page stop in the middle of showing it.
        let Some(task) = response.task else {
            return;
        };
        self.out.push(Effect::ShowDetails {
            task_id: task_id.to_owned(),
        });
        self.last_details = Some(task_id.to_owned());
        let disabled = task
            .auto_resubmit_timeout
            .is_some_and(|timeout| timeout <= 0);
        if !self.countdowns.contains(&task.task_id) && !disabled {
            let remaining = task
                .remaining_time
                .or(task.auto_resubmit_timeout)
                .map_or(f64::NAN, |seconds| seconds as f64);
            let total = task.auto_resubmit_timeout.map(|timeout| timeout as f64);
            self.countdowns
                .start(&task.task_id, remaining, total, &mut self.out);
        }
        self.out.push(Effect::ApplyPendingFocus);
    }
}

/// `_withinGap`: a time that lies in the future was written by a clock that has been set back,
/// and holds nothing.
pub fn within_gap(since: f64, now: f64, gap_ms: f64) -> bool {
    since > 0.0 && now >= since && now - since < gap_ms
}

#[cfg(test)]
mod tests {
    use super::*;
    use aiia_types::TasksResponse;

    fn task(id: &str, status: TaskStatus, timeout: Option<i64>, remaining: Option<i64>) -> Task {
        Task {
            task_id: id.to_owned(),
            status,
            prompt: format!("prompt of {id}"),
            auto_resubmit_timeout: timeout,
            remaining_time: remaining,
            ..Task::default()
        }
    }

    fn list(tasks: Vec<Task>) -> ReadResult {
        ReadResult::Body {
            body: TasksResponse {
                success: true,
                tasks: Some(tasks),
                stats: None,
                server_time: None,
                error: None,
            },
            page: PageFacts::default(),
            storage: StorageFacts::default(),
        }
    }

    fn board() -> Board {
        Board::new(BoardConfig::default())
    }

    fn fetch_ticket(effects: &[Effect]) -> u64 {
        effects
            .iter()
            .find_map(|effect| match effect {
                Effect::FetchTasks { ticket } => Some(*ticket),
                _ => None,
            })
            .expect("a fetch")
    }

    fn apply(board: &mut Board, now: i64, tasks: Vec<Task>) -> Vec<Effect> {
        let started = board.handle(
            now,
            Input::ReadTasks {
                reason: ReadReason::Manual,
            },
        );
        let ticket = fetch_ticket(&started);
        board.handle(
            now,
            Input::ReadAnswered {
                ticket,
                result: list(tasks),
            },
        )
    }

    #[test]
    fn a_hidden_page_reads_only_for_the_stream() {
        let mut board = Board::new(BoardConfig {
            hidden: true,
            deep_link: String::new(),
        });
        let polled = board.handle(
            0,
            Input::ReadTasks {
                reason: ReadReason::Poll,
            },
        );
        assert_eq!(
            polled,
            [Effect::ReadFinished {
                reason: ReadReason::Poll,
                ok: false
            }]
        );
        let streamed = board.handle(
            0,
            Input::ReadTasks {
                reason: ReadReason::Sse,
            },
        );
        assert!(matches!(streamed[..], [Effect::FetchTasks { ticket: 1 }]));
    }

    #[test]
    fn a_new_read_aborts_the_old_one_and_the_old_one_ends_last() {
        let mut board = board();
        board.handle(
            0,
            Input::ReadTasks {
                reason: ReadReason::Poll,
            },
        );
        let effects = board.handle(
            10,
            Input::ReadTasks {
                reason: ReadReason::Manual,
            },
        );
        assert_eq!(
            effects,
            [
                Effect::AbortRead { ticket: 1 },
                Effect::FetchTasks { ticket: 2 },
                Effect::ReadFinished {
                    reason: ReadReason::Poll,
                    ok: false
                },
            ]
        );
        // The late answer of the aborted read is ignored.
        let late = board.handle(
            20,
            Input::ReadAnswered {
                ticket: 1,
                result: ReadResult::Failed,
            },
        );
        assert!(late.is_empty());
    }

    #[test]
    fn the_first_list_starts_the_countdown_and_shows_the_first_task() {
        let mut board = board();
        let effects = apply(
            &mut board,
            1_000,
            vec![
                task("a", TaskStatus::Pending, Some(60), Some(50)),
                task("b", TaskStatus::Pending, Some(60), Some(60)),
            ],
        );
        assert!(effects.contains(&Effect::SetTimer {
            timer: Timer::Ticker,
            delay_ms: 1000,
            repeat: true
        }));
        assert!(effects.contains(&Effect::SnapshotLoaded));
        assert!(effects.contains(&Effect::ActiveChanged {
            from: None,
            to: Some("a".to_owned())
        }));
        assert_eq!(board.active_task_id(), Some("a"));
        assert_eq!(
            board.countdown_view("a"),
            Some(Countdown {
                remaining: 50.0,
                timeout: 60.0
            })
        );
        assert!(matches!(
            effects.last(),
            Some(Effect::ReadFinished { ok: true, .. })
        ));
        // The first list is no news.
        assert!(!effects.iter().any(|e| matches!(e, Effect::Notify { .. })));
    }

    #[test]
    fn a_later_task_is_announced_once_after_150_ms() {
        let mut board = board();
        apply(
            &mut board,
            0,
            vec![task("a", TaskStatus::Active, Some(60), Some(60))],
        );
        let first = apply(
            &mut board,
            1_000,
            vec![
                task("a", TaskStatus::Active, Some(60), Some(59)),
                task("b", TaskStatus::Pending, Some(60), Some(60)),
            ],
        );
        assert!(first.contains(&Effect::SetTimer {
            timer: Timer::NewTaskHint,
            delay_ms: 150,
            repeat: false
        }));
        let second = apply(
            &mut board,
            1_050,
            vec![
                task("a", TaskStatus::Active, Some(60), Some(58)),
                task("b", TaskStatus::Pending, Some(60), Some(59)),
                task("c", TaskStatus::Pending, Some(60), Some(60)),
            ],
        );
        assert!(second.contains(&Effect::ClearTimer {
            timer: Timer::NewTaskHint
        }));
        let fired = board.handle(
            1_200,
            Input::Timer {
                timer: Timer::NewTaskHint,
            },
        );
        assert_eq!(
            fired,
            [Effect::Notify {
                count: 2,
                summary: String::new()
            }]
        );
    }

    #[test]
    fn a_task_that_left_is_forgotten_with_its_countdown() {
        let mut board = board();
        apply(
            &mut board,
            0,
            vec![
                task("a", TaskStatus::Active, Some(60), Some(60)),
                task("b", TaskStatus::Pending, Some(60), Some(60)),
            ],
        );
        let effects = apply(
            &mut board,
            1_000,
            vec![task("a", TaskStatus::Active, Some(60), Some(59))],
        );
        assert!(effects.contains(&Effect::RememberUnsent {
            removed: vec!["b".to_owned()],
            completed: vec![]
        }));
        assert!(effects.contains(&Effect::ForgetTask {
            task_id: "b".to_owned()
        }));
        assert_eq!(board.countdown_view("b"), None);
    }

    #[test]
    fn a_list_that_arrives_during_a_switch_is_held_until_it_settles() {
        let mut board = board();
        apply(
            &mut board,
            0,
            vec![task("a", TaskStatus::Active, Some(60), Some(60))],
        );
        let started = board.handle(
            100,
            Input::ReadTasks {
                reason: ReadReason::Poll,
            },
        );
        let ticket = fetch_ticket(&started);
        board.handle(
            110,
            Input::SwitchBegan {
                task_id: "a".to_owned(),
            },
        );
        let answered = board.handle(
            120,
            Input::ReadAnswered {
                ticket,
                result: list(vec![task("a", TaskStatus::Active, Some(60), Some(1))]),
            },
        );
        assert_eq!(
            answered,
            [Effect::ReadFinished {
                reason: ReadReason::Poll,
                ok: false
            }]
        );
        assert_eq!(board.state().held_read, "switch-settled");
        let settled = board.handle(400, Input::SwitchSettled);
        assert!(matches!(settled[..], [Effect::FetchTasks { .. }]));
    }

    #[test]
    fn a_list_that_was_asked_before_a_switch_is_read_again() {
        let mut board = board();
        apply(
            &mut board,
            0,
            vec![task("a", TaskStatus::Active, Some(60), Some(60))],
        );
        let started = board.handle(
            100,
            Input::ReadTasks {
                reason: ReadReason::Poll,
            },
        );
        let ticket = fetch_ticket(&started);
        board.handle(
            110,
            Input::SwitchBegan {
                task_id: "a".to_owned(),
            },
        );
        board.handle(115, Input::SwitchSettled);
        let answered = board.handle(
            120,
            Input::ReadAnswered {
                ticket,
                result: list(vec![task("a", TaskStatus::Active, Some(60), Some(1))]),
            },
        );
        assert_eq!(
            answered,
            [
                Effect::SetTimer {
                    timer: Timer::ReadAgain,
                    delay_ms: 0,
                    repeat: false
                },
                Effect::ReadFinished {
                    reason: ReadReason::Poll,
                    ok: false
                },
            ]
        );
        let again = board.handle(
            120,
            Input::Timer {
                timer: Timer::ReadAgain,
            },
        );
        assert!(matches!(again[..], [Effect::FetchTasks { .. }]));
    }

    #[test]
    fn a_401_reloads_once_and_then_only_tells_the_reader() {
        let mut board = board();
        let ticket = fetch_ticket(&board.handle(
            100_000,
            Input::ReadTasks {
                reason: ReadReason::Poll,
            },
        ));
        let first = board.handle(
            100_000,
            Input::ReadAnswered {
                ticket,
                result: ReadResult::SignedOut {
                    typed_input: false,
                    reload_mark: None,
                },
            },
        );
        assert_eq!(
            first,
            [
                Effect::Store {
                    key: SIGN_IN_RELOAD_MARK_KEY,
                    value: "100000".to_owned()
                },
                Effect::Reload,
                Effect::ReadFinished {
                    reason: ReadReason::Poll,
                    ok: false
                },
            ]
        );
        let ticket = fetch_ticket(&board.handle(
            110_000,
            Input::ReadTasks {
                reason: ReadReason::Poll,
            },
        ));
        let second = board.handle(
            110_000,
            Input::ReadAnswered {
                ticket,
                result: ReadResult::SignedOut {
                    typed_input: false,
                    reload_mark: Some("100000".to_owned()),
                },
            },
        );
        assert_eq!(second[0], Effect::ShowSignInEnded);
    }

    #[test]
    fn a_gap_ignores_a_time_in_the_future() {
        assert!(within_gap(100.0, 110.0, 30.0));
        assert!(!within_gap(100.0, 130.0, 30.0));
        assert!(!within_gap(100.0, 90.0, 30.0));
        assert!(!within_gap(0.0, 10.0, 30.0));
    }

    #[test]
    fn the_offset_to_the_server_clock_comes_from_the_list_and_a_zero_says_nothing() {
        fn read_with(board: &mut Board, now: i64, server_time: Option<f64>) {
            let ticket = fetch_ticket(&board.handle(
                now,
                Input::ReadTasks {
                    reason: ReadReason::Manual,
                },
            ));
            board.handle(
                now,
                Input::ReadAnswered {
                    ticket,
                    result: ReadResult::Body {
                        body: TasksResponse {
                            success: true,
                            tasks: Some(Vec::new()),
                            stats: None,
                            server_time,
                            error: None,
                        },
                        page: PageFacts::default(),
                        storage: StorageFacts::default(),
                    },
                },
            );
        }
        let mut board = board();
        assert_eq!(board.server_offset_s(), 0.0);
        read_with(&mut board, 10_000, Some(15.0));
        assert_eq!(board.server_offset_s(), 5.0);
        read_with(&mut board, 20_000, Some(0.0));
        assert_eq!(board.server_offset_s(), 5.0);
        read_with(&mut board, 30_000, None);
        assert_eq!(board.server_offset_s(), 5.0);
        read_with(&mut board, 40_000, Some(38.5));
        assert_eq!(board.server_offset_s(), -1.5);
    }
}
