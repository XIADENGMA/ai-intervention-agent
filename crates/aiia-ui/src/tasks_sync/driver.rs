//! The driver of the live updates: it connects the two machines of `aiia-ui-core` to the browser
//! and to `AppCtx`.
//!
//! `LiveSync` decides when to read the list. `Board` reads it and applies it. Each has one entry,
//! `handle(now_ms, input)`, which gives back the effects to carry out. The driver carries them
//! out, in order, and feeds what happened back as inputs, as `api/ui-live.md` describes.
//!
//! The machines never wait and never touch the page, so one can feed the other from inside an
//! effect loop. No borrow of a machine is held while its effects run.
//!
//! Three hazards shape the code. A guard that the browser is running must not be dropped from its
//! own callback, so a stream, a channel or a timer that goes while its callback runs waits in the
//! graveyard until the callback has returned. A late answer must find the world as it was asked,
//! so every request carries a ticket and an answer without a live ticket is dropped. A hook that
//! another slice wrote may call back into the seams, so effects run with nothing borrowed.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::{Rc, Weak};

use aiia_types::page::{ConfigResponse, FeedbackPromptsResponse};
use aiia_types::{TaskDetail, TaskDetailResponse};
use aiia_ui_core::backoff::SseStatus;
use aiia_ui_core::board::{
    self, Board, BoardConfig, PageFacts, ReadResult, SIGN_IN_RELOAD_MARK_KEY, StorageFacts,
};
use aiia_ui_core::leader::{self, CHANNEL_NAME};
use aiia_ui_core::live::{self, LiveConfig, LiveSync, PageEvent, TimerKind};
use aiia_ui_core::sse_events::{CONFIG_CHANGED_KEY, config_changed_hint};
use aiia_ui_core::status::{StatusKind, TOAST_MS};
use aiia_ui_core::task_diff::{
    Countdown as CountdownView, NOTIFICATION_SETTINGS_WAIT_MS, OFFLINE_RECOVERY_MARK_KEY,
    SEEN_TASK_IDS_KEY,
};
use aiia_ui_web::http::{AbortHandle, HttpError};
use futures_util::future::join;
use leptos::prelude::{GetUntracked, Set, WithValue};

use crate::app_ctx::AppCtx;
use crate::seams::{HookHub, Live, LocalFuture, SharedMode};
use crate::state::{ConnState, TaskId};
use crate::tasks_sync::browser::{Browser, ChannelPort, PageNotice, STREAM_EVENTS, SourceEvent};
use crate::tasks_sync::facts;
use crate::tasks_sync::net::{self, RawRead};
use crate::tasks_sync::oneshot;
use crate::tasks_sync::page::{Page, Part};
use crate::tasks_sync::pill;
use crate::tasks_sync::timers::{Graveyard, OnFire, TimerSlots};

/// How long a failed start of multi-task support waits before it tries again
/// (`app.js:2480-2486`).
pub const BOOT_RETRY_MS: u32 = 3000;

/// The first argument of the `console.error` of a details load that failed.
const DETAILS_FAILED: &str = "Load task details failed:";

const LIVE_TIMER_COUNT: usize = 7;
const BOARD_TIMER_COUNT: usize = 4;
const ONCE_SETTINGS_WAIT: usize = 0;
const ONCE_BOOT_RETRY: usize = 1;
const ONCE_TIMER_COUNT: usize = 2;

const fn live_index(timer: TimerKind) -> usize {
    match timer {
        TimerKind::Poll => 0,
        TimerKind::HealthCheck => 1,
        TimerKind::Reconnect => 2,
        TimerKind::Debounce => 3,
        TimerKind::Election => 4,
        TimerKind::Watchdog => 5,
        TimerKind::Heartbeat => 6,
    }
}

const fn board_index(timer: board::Timer) -> usize {
    match timer {
        board::Timer::Ticker => 0,
        board::Timer::NewTaskHint => 1,
        board::Timer::DeepLink => 2,
        board::Timer::ReadAgain => 3,
    }
}

/// Whether a timer of the board queues up instead of replacing the one before it. The board says
/// so in its own documentation: a read that a switch threw away is made again, and a deep link is
/// followed, once each time they were asked for.
const fn board_timer_queues(timer: board::Timer) -> bool {
    matches!(timer, board::Timer::ReadAgain | board::Timer::DeepLink)
}

fn clamp_ms(ms: u64) -> u32 {
    u32::try_from(ms).unwrap_or(u32::MAX)
}

/// The effects of a list that the page applies before it assigns the new list. The old page
/// remembers unsent text, forgets the tasks that went and starts the countdowns of new tasks
/// while `currentTasks` still holds the old list. Everything after them sees the new one.
fn runs_on_the_old_list(effect: &board::Effect) -> bool {
    use board::Effect::{
        AbortRead, ClearTimer, Draw, FetchTasks, ForgetTask, Notify, NotifyAfterSettings, Reload,
        RememberUnsent, ServiceAnswered, SetTimer, ShowSignInEnded, Store, Unstore,
    };
    matches!(
        effect,
        SetTimer { .. }
            | ClearTimer { .. }
            | FetchTasks { .. }
            | AbortRead { .. }
            | Draw { .. }
            | Notify { .. }
            | NotifyAfterSettings { .. }
            | Store { .. }
            | Unstore { .. }
            | RememberUnsent { .. }
            | ForgetTask { .. }
            | ServiceAnswered
            | Reload
            | ShowSignInEnded
    )
}

/// Run `work` with `cell` holding `value`, and put the old value back.
fn marked<T: Copy, R>(cell: &Cell<T>, value: T, work: impl FnOnce() -> R) -> R {
    let before = cell.replace(value);
    let out = work();
    cell.set(before);
    out
}

pub struct Driver {
    me: Weak<Driver>,
    ctx: AppCtx,
    browser: Rc<dyn Browser>,
    page: Rc<dyn Page>,
    live: RefCell<LiveSync>,
    board: RefCell<Board>,
    live_timers: TimerSlots,
    board_timers: TimerSlots,
    once_timers: TimerSlots,
    yard: Graveyard,
    /// The streams that are open, by the id that the machine gave them. The machine keeps one at
    /// a time, and a closed one may still be running its callback.
    sources: RefCell<Vec<(u32, Box<dyn Any>)>>,
    /// The id of the stream whose callback is running, if any.
    source_running: Cell<Option<u32>>,
    channel: RefCell<Option<Box<dyn ChannelPort>>>,
    channel_running: Cell<bool>,
    listeners: RefCell<Vec<(PageEvent, Box<dyn Any>)>>,
    /// The reads in flight, by ticket.
    reads: RefCell<HashMap<u64, AbortHandle>>,
    /// The callers of `refresh` who wait for the read of a ticket.
    read_waiters: RefCell<HashMap<u64, Vec<oneshot::Sender>>>,
    /// The caller of `refresh` whose read has not got a ticket yet.
    refreshing: RefCell<Option<oneshot::Sender>>,
    /// The details whose answer the board is working on, for the `ShowDetails` hooks.
    arrived: RefCell<Option<(String, TaskDetail)>>,
    /// `config` of `app.js` is set once `/api/config` has answered with JSON.
    config_loaded: Cell<bool>,
    /// How many feeds are running, one inside the other.
    depth: Cell<u32>,
    /// The reads that ended while a feed was running. See [`Driver::within`].
    finished: RefCell<VecDeque<(live::ReadReason, bool)>>,
    resuming: Cell<bool>,
}

impl Driver {
    /// Make the driver, register the `Live` seam, keep it for the page and start it.
    pub fn start(ctx: AppCtx, browser: Rc<dyn Browser>, page: Rc<dyn Page>) -> Rc<Self> {
        let now_ms = ctx.clock().now_ms() as i64;
        let hidden = browser.hidden();
        let client_id = leader::make_client_id(now_ms, browser.random());
        let live = LiveSync::new(LiveConfig {
            client_id,
            hidden,
            event_source: browser.event_source_supported(),
            channel: browser.probe_channel(CHANNEL_NAME),
        });
        let deep_link = facts::deep_link_id(|name| browser.query_param(name));
        let board = Board::new(BoardConfig { hidden, deep_link });
        let scheduler = ctx.scheduler();
        let yard = Graveyard::new(ctx.spawner());
        let driver = Rc::new_cyclic(|me| Self {
            me: me.clone(),
            ctx,
            browser,
            page,
            live: RefCell::new(live),
            board: RefCell::new(board),
            live_timers: TimerSlots::new(Rc::clone(&scheduler), yard.clone(), LIVE_TIMER_COUNT),
            board_timers: TimerSlots::new(Rc::clone(&scheduler), yard.clone(), BOARD_TIMER_COUNT),
            once_timers: TimerSlots::new(scheduler, yard.clone(), ONCE_TIMER_COUNT),
            yard,
            sources: RefCell::new(Vec::new()),
            source_running: Cell::new(None),
            channel: RefCell::new(None),
            channel_running: Cell::new(false),
            listeners: RefCell::new(Vec::new()),
            reads: RefCell::new(HashMap::new()),
            read_waiters: RefCell::new(HashMap::new()),
            refreshing: RefCell::new(None),
            arrived: RefCell::new(None),
            config_loaded: Cell::new(false),
            depth: Cell::new(0),
            finished: RefCell::new(VecDeque::new()),
            resuming: Cell::new(false),
        });
        let handle = Rc::new(LiveHandle(Rc::clone(&driver)));
        ctx.update_seams(|seams| seams.live = handle);
        ctx.keep(Kept(Rc::clone(&driver)));
        // The board hears of the page being hidden whether or not the poll has started.
        driver.listen(PageEvent::VisibilityChange);
        driver.begin();
        driver
    }

    fn now_ms(&self) -> i64 {
        self.ctx.clock().now_ms() as i64
    }

    fn hooks(&self) -> Rc<HookHub> {
        self.ctx.seams().hooks
    }

    fn weak(&self) -> Weak<Driver> {
        self.me.clone()
    }

    fn spawn(&self, task: impl std::future::Future<Output = ()> + 'static) {
        self.ctx.spawner().spawn(Box::pin(task));
    }

    /// Give `LiveSync` an input and carry out what it says.
    pub fn feed_live(self: &Rc<Self>, input: live::Input) {
        self.within(|| {
            let effects = self.live.borrow_mut().handle(self.now_ms(), input);
            self.run_live(effects);
        });
    }

    /// Give `Board` an input and carry out what it says.
    pub fn feed_board(self: &Rc<Self>, input: board::Input) {
        self.within(|| {
            let effects = self.board.borrow_mut().handle(self.now_ms(), input);
            self.run_board(effects);
        });
    }

    /// Run `work` one level deeper than the caller. A read that ends inside it does not tell the
    /// machine at once. It tells it when the outermost level ends, because the code that awaited
    /// `fetchAndApplyTasks` resumed only after the stack above it had unwound. A poll that starts
    /// again while a read is in flight finds its new timer set first, and the aborted read then
    /// schedules the next poll over it, as in the old page.
    fn within(self: &Rc<Self>, work: impl FnOnce()) {
        self.depth.set(self.depth.get() + 1);
        work();
        self.depth.set(self.depth.get() - 1);
        if self.depth.get() == 0 {
            self.resume_readers();
        }
    }

    fn resume_readers(self: &Rc<Self>) {
        if self.resuming.replace(true) {
            return;
        }
        loop {
            let next = self.finished.borrow_mut().pop_front();
            let Some((reason, ok)) = next else {
                break;
            };
            let random = Some(self.browser.random());
            self.feed_live(live::Input::ReadDone { reason, ok, random });
        }
        self.resuming.set(false);
    }

    fn run_live(self: &Rc<Self>, effects: Vec<live::Effect>) {
        for effect in effects {
            match effect {
                live::Effect::SetTimer {
                    timer,
                    delay_ms,
                    repeat,
                } => self.set_live_timer(timer, delay_ms, repeat),
                live::Effect::ClearTimer { timer } => self.live_timers.clear(live_index(timer)),
                live::Effect::OpenSource { source, url } => self.open_source(source, &url),
                live::Effect::CloseSource { source } => self.close_source(source),
                live::Effect::OpenChannel { name } => self.open_channel(&name),
                live::Effect::CloseChannel => self.close_channel(),
                live::Effect::Post { message } => self.post(&message),
                live::Effect::Status { state } => self.show_status(state),
                live::Effect::ReadTasks { reason } => {
                    self.feed_board(board::Input::ReadTasks { reason });
                }
                live::Effect::AbortRead => self.feed_board(board::Input::AbortRead),
                live::Effect::Listen { event } => self.listen(event),
                live::Effect::ConfigChanged { data } => self.config_changed(&data),
            }
        }
    }

    fn set_live_timer(self: &Rc<Self>, timer: TimerKind, delay_ms: u64, repeat: bool) {
        let weak = self.weak();
        let on_fire: OnFire = Rc::new(move |number| {
            if let Some(driver) = weak.upgrade() {
                driver.live_timer_fired(timer, number);
            }
        });
        self.live_timers
            .set(live_index(timer), clamp_ms(delay_ms), repeat, on_fire);
    }

    fn live_timer_fired(self: &Rc<Self>, timer: TimerKind, number: u64) {
        self.live_timers.fire(live_index(timer), number, || {
            self.feed_live(live::Input::Timer { timer });
        });
    }

    fn open_source(self: &Rc<Self>, source: u32, url: &str) {
        let weak = self.weak();
        let on_event: Rc<dyn Fn(SourceEvent)> = Rc::new(move |event| {
            if let Some(driver) = weak.upgrade() {
                driver.source_event(source, event);
            }
        });
        match self.browser.open_source(url, STREAM_EVENTS, on_event) {
            Ok(guard) => self.sources.borrow_mut().push((source, guard)),
            Err(reason) => {
                // The browser refused to make the stream. It looks the same as a stream that
                // failed at once: the machine schedules the next try. The old page has no case
                // for this and lets the error reach its caller.
                self.browser
                    .warn(&format!("The task stream could not be opened: {reason}"));
                self.feed_live(live::Input::SseError { source });
            }
        }
    }

    fn source_event(self: &Rc<Self>, source: u32, event: SourceEvent) {
        let input = match event {
            SourceEvent::Open => live::Input::SseOpen { source },
            SourceEvent::Error => live::Input::SseError { source },
            SourceEvent::Message {
                name,
                data,
                last_event_id,
            } => live::Input::SseEvent {
                source,
                name,
                data,
                last_event_id,
            },
        };
        marked(&self.source_running, Some(source), || self.feed_live(input));
    }

    fn close_source(&self, source: u32) {
        let guard = {
            let mut sources = self.sources.borrow_mut();
            sources
                .iter()
                .position(|(id, _)| *id == source)
                .map(|index| sources.remove(index).1)
        };
        let Some(guard) = guard else {
            return;
        };
        if self.source_running.get() == Some(source) {
            self.yard.bury(guard);
        } else {
            drop(guard);
        }
    }

    fn open_channel(self: &Rc<Self>, name: &str) {
        let weak = self.weak();
        let on_message: Rc<dyn Fn(serde_json::Value)> = Rc::new(move |message| {
            if let Some(driver) = weak.upgrade() {
                marked(&driver.channel_running, true, || {
                    driver.feed_live(live::Input::ChannelMessage { message });
                });
            }
        });
        match self.browser.open_channel(name, on_message) {
            Ok(channel) => *self.channel.borrow_mut() = Some(channel),
            Err(reason) => {
                self.browser.warn(&format!(
                    "The channel to the other tabs could not be opened: {reason}"
                ));
            }
        }
    }

    fn close_channel(&self) {
        let channel = self.channel.borrow_mut().take();
        let Some(channel) = channel else {
            return;
        };
        if self.channel_running.get() {
            self.yard.bury(Box::new(channel));
        } else {
            drop(channel);
        }
    }

    fn post(&self, message: &leader::Post) {
        let Ok(value) = serde_json::to_value(message) else {
            return;
        };
        let channel = self.channel.borrow();
        if let Some(channel) = channel.as_ref() {
            channel.post(&value);
        }
    }

    /// `_setSseStatus` (`multi_task.js:940-964`).
    fn show_status(&self, state: SseStatus) {
        let state = ConnState::from(state);
        self.ctx.conn.set(state);
        let translate = self.ctx.seams().translate;
        self.page
            .show_pill(&pill::pill(state, |key| translate.t(key, None)));
    }

    /// The `config_changed` notice (`multi_task.js:1079-1121`): the text comes from the language
    /// table, or from the event when the table has none.
    fn config_changed(&self, data: &str) {
        let seams = self.ctx.seams();
        let translated = seams.translate.t(CONFIG_CHANGED_KEY, None);
        seams
            .status
            .toast(&config_changed_hint(&translated, data), TOAST_MS);
    }

    /// Listen for one kind of page event, once. The machine asks for each kind when polling
    /// starts, and the visibility listener is there from the start.
    fn listen(self: &Rc<Self>, event: PageEvent) {
        if self
            .listeners
            .borrow()
            .iter()
            .any(|(kind, _)| *kind == event)
        {
            return;
        }
        let weak = self.weak();
        let on_notice: Rc<dyn Fn(PageNotice)> = Rc::new(move |notice| {
            if let Some(driver) = weak.upgrade() {
                driver.notice(notice);
            }
        });
        match self.browser.listen(event, on_notice) {
            Ok(guard) => self.listeners.borrow_mut().push((event, guard)),
            Err(reason) => self
                .browser
                .warn(&format!("A page listener could not be added: {reason}")),
        }
    }

    fn notice(self: &Rc<Self>, notice: PageNotice) {
        match notice {
            PageNotice::Visibility { hidden } => {
                // The board first. A read that the machine asks for on the way back must find the
                // board awake.
                self.feed_board(board::Input::Visibility { hidden });
                self.feed_live(live::Input::Visibility { hidden });
            }
            PageNotice::BeforeUnload => self.feed_live(live::Input::BeforeUnload),
            PageNotice::Online => self.feed_live(live::Input::Online),
            PageNotice::PageShow { persisted } => {
                self.feed_live(live::Input::PageShow { persisted });
            }
        }
    }

    fn run_board(self: &Rc<Self>, effects: Vec<board::Effect>) {
        let mut synced = false;
        for effect in effects {
            if !synced && !runs_on_the_old_list(&effect) {
                self.sync_state();
                synced = true;
            }
            self.board_effect(effect);
        }
        if !synced {
            self.sync_state();
        }
    }

    /// Copy what the board holds into `AppCtx`, where the other slices read it.
    fn sync_state(&self) {
        let (tasks, offset_s) = {
            let board = self.board.borrow();
            (board.tasks().to_vec(), board.server_offset_s())
        };
        if self.ctx.tasks.get_untracked() != tasks {
            self.ctx.tasks.set(tasks);
        }
        let offset_ms = facts::offset_ms(offset_s);
        if self.ctx.offset_ms.get_untracked() != offset_ms {
            self.ctx.offset_ms.set(offset_ms);
        }
    }

    fn board_effect(self: &Rc<Self>, effect: board::Effect) {
        use board::Effect;
        match effect {
            Effect::SetTimer {
                timer,
                delay_ms,
                repeat,
            } => self.set_board_timer(timer, delay_ms, repeat),
            Effect::ClearTimer { timer } => {
                if !board_timer_queues(timer) {
                    self.board_timers.clear(board_index(timer));
                }
            }
            Effect::FetchTasks { ticket } => self.start_read(ticket),
            Effect::AbortRead { ticket } => self.abort_read(ticket),
            Effect::ReadFinished { reason, ok } => {
                self.finished.borrow_mut().push_back((reason, ok));
            }
            Effect::SnapshotLoaded => {
                self.ctx.snapshot_loaded.set(true);
                self.feed_live(live::Input::SnapshotLoaded);
            }
            Effect::ServiceAnswered => self.hooks().each(|hooks| hooks.service_answered()),
            Effect::Draw {
                task_id,
                remaining,
                offset,
            } => {
                let id = TaskId::new(task_id);
                self.hooks()
                    .each(|hooks| hooks.draw(&id, remaining, offset));
            }
            Effect::Extend { task_id } => self.start_extend(task_id),
            Effect::AutoSubmit { task_id } => {
                let id = TaskId::new(task_id);
                self.hooks().each(|hooks| hooks.auto_submit(&id));
            }
            Effect::Notify { count, summary } => self.announce(count, &summary),
            Effect::NotifyAfterSettings { count, summary } => {
                self.announce_after_settings(count, summary);
            }
            Effect::Store { key, value } => {
                self.ctx.session().set(key, &value);
            }
            Effect::Unstore { key } => {
                self.ctx.session().remove(key);
            }
            Effect::RememberUnsent { removed, completed } => {
                let removed: Vec<TaskId> = removed.into_iter().map(TaskId::new).collect();
                let completed: Vec<TaskId> = completed.into_iter().map(TaskId::new).collect();
                self.hooks()
                    .each(|hooks| hooks.remember_unsent(&removed, &completed));
            }
            Effect::ForgetTask { task_id } => {
                let id = TaskId::new(task_id);
                self.ctx.seams().tabs.clear_local(&id);
                // The slice that owns the tabs may keep more than the record. The record itself
                // goes in any case.
                self.ctx.clear_task_local(&id);
            }
            Effect::ActiveChanged { from: _, to } => {
                let next = to.map(TaskId::new);
                self.ctx.seams().tabs.set_active(next.clone());
                if self.ctx.active.get_untracked() != next {
                    self.ctx.active.set(next);
                }
            }
            Effect::ShowRememberedOptions => {
                self.hooks().each(|hooks| hooks.show_remembered_options());
            }
            Effect::RecolorRings { from, to } => {
                let from = from.map(TaskId::new);
                let to = to.map(TaskId::new);
                self.ctx
                    .seams()
                    .tabs
                    .ring_colors(from.as_ref(), to.as_ref());
            }
            Effect::ShowContentPage => self.show_content_page(),
            Effect::ShowNoContentPage => self.show_no_content_page(),
            Effect::RenderTabs => self.ctx.seams().tabs.render(),
            Effect::LoadDetails { task_id } => self.start_details(task_id, None),
            Effect::SwitchTask { task_id } => {
                let id = TaskId::new(task_id);
                self.hooks().each(|hooks| hooks.switch_task(&id));
            }
            Effect::RememberOptions {
                task_id,
                options,
                defaults,
            } => {
                // The rule and the record are those of the option boxes, which own
                // `rememberTaskOptionSet`.
                self.ctx
                    .seams()
                    .options
                    .remember(&TaskId::new(task_id), &options, &defaults);
            }
            Effect::ShowDetails { task_id } => self.show_details(task_id),
            Effect::ApplyPendingFocus => {
                self.hooks().each(|hooks| hooks.apply_pending_focus());
            }
            Effect::Reload => self.browser.reload(),
            Effect::ShowSignInEnded => {
                let seams = self.ctx.seams();
                seams.status.status(
                    &seams.translate.t("status.signInEnded", None),
                    StatusKind::Error,
                );
            }
        }
    }

    fn set_board_timer(self: &Rc<Self>, timer: board::Timer, delay_ms: u32, repeat: bool) {
        let weak = self.weak();
        let on_fire: OnFire = Rc::new(move |number| {
            if let Some(driver) = weak.upgrade() {
                driver.board_timer_fired(timer, number);
            }
        });
        let name = board_index(timer);
        if board_timer_queues(timer) {
            self.board_timers.queue(name, delay_ms, on_fire);
        } else {
            self.board_timers.set(name, delay_ms, repeat, on_fire);
        }
    }

    fn board_timer_fired(self: &Rc<Self>, timer: board::Timer, number: u64) {
        self.board_timers.fire(board_index(timer), number, || {
            self.feed_board(board::Input::Timer { timer });
        });
    }

    fn start_read(self: &Rc<Self>, ticket: u64) {
        let abort = AbortHandle::new();
        self.reads.borrow_mut().insert(ticket, abort.clone());
        let waiting = self.refreshing.borrow_mut().take();
        if let Some(sender) = waiting {
            self.read_waiters
                .borrow_mut()
                .entry(ticket)
                .or_default()
                .push(sender);
        }
        let weak = self.weak();
        let http = self.ctx.http();
        self.spawn(async move {
            let raw = net::read_tasks(http.as_ref(), &abort).await;
            if let Some(driver) = weak.upgrade() {
                driver.read_answered(ticket, raw);
            }
        });
    }

    fn abort_read(&self, ticket: u64) {
        let abort = self.reads.borrow_mut().remove(&ticket);
        if let Some(abort) = abort {
            abort.abort();
        }
        // The caller of `refresh` hears at once, as the old promise ended with the abort.
        let waiters = self.read_waiters.borrow_mut().remove(&ticket);
        drop(waiters);
    }

    fn read_answered(self: &Rc<Self>, ticket: u64, raw: RawRead) {
        let live = self.reads.borrow_mut().remove(&ticket).is_some();
        if live {
            let result = self.read_result(raw);
            self.feed_board(board::Input::ReadAnswered { ticket, result });
        }
        let waiters = self.read_waiters.borrow_mut().remove(&ticket);
        drop(waiters);
    }

    /// Add the facts that the board cannot see to what the request found.
    fn read_result(&self, raw: RawRead) -> ReadResult {
        match raw {
            RawRead::Failed => ReadResult::Failed,
            RawRead::SignedOut => ReadResult::SignedOut {
                typed_input: self.has_typed_input(),
                reload_mark: self.ctx.session().get(SIGN_IN_RELOAD_MARK_KEY),
            },
            RawRead::Body(body) => ReadResult::Body {
                body: *body,
                page: PageFacts {
                    showing_no_content: self.page.display(Part::NoContent) == "flex",
                    showing_content: self.page.display(Part::Content) == "block",
                },
                storage: self.storage_facts(),
            },
        }
    }

    fn has_typed_input(&self) -> bool {
        let active = self.board.borrow().active_task_id().map(TaskId::from);
        let shown_images = self.ctx.seams().images.count();
        let box_text = self.page.answer_text();
        self.ctx.per_task.with_value(|per_task| {
            facts::has_typed_input(&box_text, shown_images, per_task, active.as_ref())
        })
    }

    /// What the session storage holds for the first list. The mark of a recovery is read only
    /// while no list has been applied, and the board removes it with an `Unstore`.
    fn storage_facts(&self) -> StorageFacts {
        if self.ctx.snapshot_loaded.get_untracked() {
            return StorageFacts::default();
        }
        let session = self.ctx.session();
        StorageFacts {
            offline_mark: session.get(OFFLINE_RECOVERY_MARK_KEY),
            seen_ids: session.get(SEEN_TASK_IDS_KEY),
        }
    }

    fn start_details(self: &Rc<Self>, task_id: String, done: Option<oneshot::Sender>) {
        let weak = self.weak();
        let http = self.ctx.http();
        self.spawn(async move {
            let response = net::read_details(http.as_ref(), &task_id).await;
            if let Some(driver) = weak.upgrade() {
                driver.details_answered(task_id, response);
            }
            drop(done);
        });
    }

    fn details_answered(self: &Rc<Self>, task_id: String, response: Option<TaskDetailResponse>) {
        self.log_failed_details(&task_id, response.as_ref());
        let task = response.as_ref().and_then(|answer| answer.task.clone());
        let before = self
            .arrived
            .replace(task.map(|task| (task_id.clone(), task)));
        self.feed_board(board::Input::DetailsLoaded {
            task_id,
            response: response.map(Box::new),
        });
        *self.arrived.borrow_mut() = before;
    }

    /// The `console.error` lines of `loadTaskDetails`. A request that failed, or a body that is not
    /// JSON, is logged for any task. An answer that says no is logged only for the active task,
    /// because the answer of another task returns before that line.
    fn log_failed_details(&self, task_id: &str, response: Option<&TaskDetailResponse>) {
        let active = self.board.borrow().active_task_id() == Some(task_id);
        let detail = match response {
            None => "the request failed or its body was not JSON".to_owned(),
            Some(_) if !active => return,
            Some(answer) if !answer.success => {
                answer.error.as_deref().unwrap_or("undefined").to_owned()
            }
            Some(answer) if answer.task.is_none() => "the answer has no task".to_owned(),
            Some(_) => return,
        };
        self.browser.error(DETAILS_FAILED, &detail);
    }

    fn show_details(&self, task_id: String) {
        let arrived = self.arrived.borrow().clone();
        let id = TaskId::new(task_id);
        if let Some((arrived_id, task)) = arrived
            && arrived_id == id.as_str()
        {
            self.hooks().each(|hooks| hooks.show_details(&id, &task));
        }
    }

    fn start_extend(self: &Rc<Self>, task_id: String) {
        let weak = self.weak();
        let http = self.ctx.http();
        self.spawn(async move {
            let (ok, body) = net::post_typing_extend(http.as_ref(), &task_id).await;
            if let Some(driver) = weak.upgrade() {
                driver.feed_board(board::Input::ExtendAnswered { task_id, ok, body });
            }
        });
    }

    /// `showNewTaskNotification(count, undefined, summary)`.
    fn announce(&self, count: u32, summary: &str) {
        let count = usize::try_from(count).unwrap_or(usize::MAX);
        self.ctx.seams().new_task_hint.show(count, &[], summary);
    }

    /// `_afterNotificationSettings` (`multi_task.js:2056-2070`): the notice waits until the
    /// settings are applied, and for 3 s at most.
    fn announce_after_settings(self: &Rc<Self>, count: u32, summary: String) {
        let weak = self.weak();
        let done = Rc::new(Cell::new(false));
        let run: Rc<dyn Fn()> = Rc::new(move || {
            if done.replace(true) {
                return;
            }
            if let Some(driver) = weak.upgrade() {
                driver.announce(count, &summary);
            }
        });
        let pending = self.hooks().first_future(|hooks| hooks.settings_applied());
        let Some(pending) = pending else {
            run();
            return;
        };
        let after = Rc::clone(&run);
        self.spawn(async move {
            pending.await;
            after();
        });
        let weak = self.weak();
        self.once_timers.queue(
            ONCE_SETTINGS_WAIT,
            NOTIFICATION_SETTINGS_WAIT_MS,
            Rc::new(move |number| {
                if let Some(driver) = weak.upgrade() {
                    driver
                        .once_timers
                        .fire(ONCE_SETTINGS_WAIT, number, || run());
                }
            }),
        );
    }

    /// `showContentPage` (`app.js:1135-1144`).
    fn show_content_page(&self) {
        let hooks = self.hooks();
        hooks.each(|hooks| hooks.leave_closed_card());
        self.page.set_display(Part::Content, "block");
        self.page.set_display(Part::NoContent, "none");
        self.page.set_no_content_mode(false);
        hooks.each(|hooks| hooks.page_switched());
        self.page.enable_inputs();
    }

    /// `showNoContentPage` (`app.js:1116-1132`). The buttons stay hidden while the card that says
    /// "service stopped" is up, and before the config has loaded.
    fn show_no_content_page(&self) {
        let hooks = self.hooks();
        self.page.set_display(Part::Content, "none");
        self.page.set_display(Part::NoContent, "flex");
        self.page.set_no_content_mode(true);
        self.page.hide_task_tabs();
        if self.config_loaded.get() && !hooks.any(|hooks| hooks.closed_card_up()) {
            self.page.set_display(Part::NoContentButtons, "block");
        }
        hooks.each(|hooks| hooks.page_switched());
    }

    /// The two things that the old page does when the document is ready. Both scripts are
    /// deferred, so `app.js` finds the document parsed and asks for the config at once, while
    /// `multi_task.js` waits for `DOMContentLoaded` and asks for the prompts a turn later. The
    /// config task is spawned first for the same order of requests.
    fn begin(self: &Rc<Self>) {
        let weak = self.weak();
        self.spawn(async move {
            Self::boot(weak).await;
        });
        let prompts = self.fetch_prompts();
        drop(prompts);
    }

    /// `initializeApp` (`app.js:2460-2486`) as far as it concerns the live updates: the config,
    /// then multi-task support, at once or 3 s later.
    async fn boot(weak: Weak<Driver>) {
        let Some(http) = weak.upgrade().map(|driver| driver.ctx.http()) else {
            return;
        };
        let answer = net::read_config(http.as_ref()).await;
        let Some(driver) = weak.upgrade() else {
            return;
        };
        if driver.config_arrived(answer) {
            drop(driver);
            Self::init_multi_task_support(weak).await;
        } else {
            let weak_retry = weak.clone();
            driver.once_timers.queue(
                ONCE_BOOT_RETRY,
                BOOT_RETRY_MS,
                Rc::new(move |number| {
                    let Some(driver) = weak_retry.upgrade() else {
                        return;
                    };
                    let weak = weak_retry.clone();
                    driver.once_timers.fire(ONCE_BOOT_RETRY, number, || {
                        driver.spawn(async move {
                            Self::init_multi_task_support(weak).await;
                        });
                    });
                }),
            );
        }
    }

    /// `loadConfig` after the request (`app.js:1027-1099`). The answer tells which page to show.
    fn config_arrived(self: &Rc<Self>, answer: Result<ConfigResponse, HttpError>) -> bool {
        let seams = self.ctx.seams();
        let config = match answer {
            Ok(config) => config,
            Err(error) => {
                self.browser.warn(&format!("Config load failed: {error}"));
                seams.status.status(
                    &seams.translate.t("status.loadFailed", None),
                    StatusKind::Error,
                );
                return false;
            }
        };
        self.config_loaded.set(true);
        if !config.has_content {
            self.show_no_content_page();
            return true;
        }
        self.show_content_page();
        self.page
            .render_prompt(seams.render.as_ref(), &config.prompt);
        self.hooks().each(|hooks| {
            hooks.show_options(
                &config.predefined_options,
                &config.predefined_options_defaults,
            );
        });
        true
    }

    /// `initMultiTaskSupport` (`multi_task.js:3956-3973`): the prompts and the first list in
    /// parallel, then the poll and the health check. The unsent bar and the autosave belong to
    /// the tabs slice, which starts them from its own `init`.
    async fn init_multi_task_support(weak: Weak<Driver>) {
        let (prompts, refreshed) = {
            let Some(driver) = weak.upgrade() else {
                return;
            };
            (driver.fetch_prompts(), driver.refresh_now())
        };
        join(prompts, refreshed).await;
        let Some(driver) = weak.upgrade() else {
            return;
        };
        driver.feed_live(live::Input::StartPolling);
        driver.feed_live(live::Input::StartHealthCheck);
    }

    /// `fetchFeedbackPromptsFresh` (`multi_task.js:808-836`). The request starts at once, and the
    /// future ends when the answer has been applied.
    fn fetch_prompts(&self) -> oneshot::Receiver {
        let (sender, receiver) = oneshot::channel();
        let weak = self.weak();
        let http = self.ctx.http();
        self.spawn(async move {
            let answer = net::read_prompts(http.as_ref()).await;
            if let Some(driver) = weak.upgrade() {
                driver.prompts_arrived(answer);
            }
            drop(sender);
        });
        receiver
    }

    fn prompts_arrived(&self, answer: Option<FeedbackPromptsResponse>) {
        let Some(answer) = answer else {
            return;
        };
        if answer.status != "success" {
            return;
        }
        let Some(config) = answer.config else {
            return;
        };
        self.ctx.prompts.set(config);
        let path = answer
            .meta
            .map(|meta| meta.config_file)
            .filter(|path| !path.is_empty());
        if let Some(path) = path {
            self.page.set_config_file_path(&path);
        }
    }

    /// `refreshTasksList()`: the read starts now, and the receiver ends with it.
    fn refresh_now(self: &Rc<Self>) -> oneshot::Receiver {
        let (sender, receiver) = oneshot::channel();
        *self.refreshing.borrow_mut() = Some(sender);
        self.feed_live(live::Input::RefreshTasksList);
        // A read that no request came out of (a hidden page, a switch that holds it) is over.
        let unused = self.refreshing.borrow_mut().take();
        drop(unused);
        receiver
    }

    /// Stop everything that the driver started: the timers, the stream, the channel, the page
    /// listeners and the reads in flight.
    fn shut_down(&self) {
        self.live_timers.clear_all();
        self.board_timers.clear_all();
        self.once_timers.clear_all();
        let sources: Vec<u32> = self.sources.borrow().iter().map(|(id, _)| *id).collect();
        for source in sources {
            self.close_source(source);
        }
        self.close_channel();
        let listeners = std::mem::take(&mut *self.listeners.borrow_mut());
        drop(listeners);
        let reads = std::mem::take(&mut *self.reads.borrow_mut());
        for abort in reads.into_values() {
            abort.abort();
        }
        self.read_waiters.borrow_mut().clear();
        let unused = self.refreshing.borrow_mut().take();
        drop(unused);
    }

    /// The state of the two machines, for a test or a debug view.
    pub fn live_state(&self) -> live::LiveState {
        self.live.borrow().state()
    }

    pub fn board_state(&self) -> board::BoardState {
        self.board.borrow().state()
    }
}

/// Keeps the driver for as long as the page lives. Another slice may still hold the `Live` seam
/// when the page goes, and the driver must not read from the network after that, so dropping this
/// closes everything that the driver opened.
struct Kept(Rc<Driver>);

impl Drop for Kept {
    fn drop(&mut self) {
        self.0.shut_down();
    }
}

/// The `Live` seam, backed by the driver.
pub struct LiveHandle(Rc<Driver>);

impl Live for LiveHandle {
    fn refresh(&self) -> LocalFuture<()> {
        Box::pin(self.0.refresh_now())
    }

    fn read(&self, reason: live::ReadReason) {
        self.0.feed_board(board::Input::ReadTasks { reason });
    }

    fn load_details(&self, id: &TaskId) -> LocalFuture<()> {
        let (sender, receiver) = oneshot::channel();
        self.0.start_details(id.as_str().to_owned(), Some(sender));
        Box::pin(receiver)
    }

    fn typed(&self) {
        self.0.feed_board(board::Input::Typed);
    }

    fn switch_began(&self, id: &TaskId) {
        self.0.feed_board(board::Input::SwitchBegan {
            task_id: id.as_str().to_owned(),
        });
    }

    fn switch_settled(&self) {
        self.0.feed_board(board::Input::SwitchSettled);
    }

    fn clear_countdown(&self, id: &TaskId) {
        self.0.feed_board(board::Input::ClearCountdown {
            task_id: id.as_str().to_owned(),
        });
    }

    fn suppress_config_echo(&self, ms: Option<f64>) {
        self.0.feed_live(live::Input::SuppressConfigEcho { ms });
    }

    fn countdown(&self, id: &TaskId) -> Option<CountdownView> {
        self.0.board.borrow().countdown_view(id.as_str())
    }

    fn is_switching(&self) -> bool {
        self.0.board.borrow().is_switching()
    }

    fn sse_connected(&self) -> bool {
        self.0.live.borrow().state().sse_connected
    }

    fn shared_mode(&self) -> SharedMode {
        let state = self.0.live.borrow().state();
        if !state.channel {
            SharedMode::Direct
        } else if state.is_leader {
            SharedMode::Leader
        } else {
            SharedMode::Follower
        }
    }

    fn refresh_page(&self) {
        self.0.browser.reload();
    }

    fn show_no_content_page(&self) {
        self.0.show_no_content_page();
    }

    fn fetch_prompts(&self) -> LocalFuture<()> {
        Box::pin(self.0.fetch_prompts())
    }
}
