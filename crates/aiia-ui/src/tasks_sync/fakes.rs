//! Stand-ins for the browser and the shell, so that the driver runs on the host.
//!
//! [`FakeBrowser`] keeps the streams, the listeners and the channels that the driver opened, and a
//! test plays the part of the network and of the user: it sends a stream event, hides the page,
//! delivers what another tab posted. [`FakePage`] keeps what the driver wrote into the shell.
//! [`World`] puts a driver, an `AppCtx` of doubles and these two together.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

use aiia_ui_core::live::{ChannelSupport, PageEvent};
use aiia_ui_web::http::{HttpError, RoutedHttp};
use leptos::prelude::GetUntracked;
use serde_json::{Value, json};

use crate::app_ctx::{AppCtx, Handles};
use crate::seams::Render;
use crate::seams::doubles::{
    EchoTranslate, FakeImages, RecordingHooks, RecordingNewTaskHint, RecordingOptions,
    RecordingStatus, RecordingTabs,
};
use crate::tasks_sync::browser::{Browser, ChannelPort, PageNotice, SourceEvent};
use crate::tasks_sync::driver::Driver;
use crate::tasks_sync::net::{CONFIG_URL, PROMPTS_URL, TASKS_URL};
use crate::tasks_sync::page::{Page, Part};
use crate::tasks_sync::pill::Pill;

/// Turns off a guard's effect when it drops, as closing a stream or removing a listener does.
struct Switch(Rc<Cell<bool>>);

impl Drop for Switch {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

struct Member {
    tab: usize,
    name: String,
    on_message: Rc<dyn Fn(Value)>,
    open: Rc<Cell<bool>>,
}

/// The channels between the tabs of one origin. Each tab has its own [`FakeBrowser`], and all of
/// them share one bus.
///
/// A post waits on the bus until a test calls [`Bus::deliver`], as a real post arrives in a later
/// task of the receiver.
#[derive(Default)]
pub struct Bus {
    members: RefCell<Vec<Member>>,
    posted: RefCell<VecDeque<(usize, String, Value)>>,
}

impl Bus {
    pub fn new() -> Rc<Self> {
        Rc::default()
    }

    /// Hand every posted message to the other open members of its channel, until none is left.
    /// A delivery may post again. Returns how many messages were delivered.
    pub fn deliver(&self) -> usize {
        let mut delivered = 0;
        loop {
            let next = self.posted.borrow_mut().pop_front();
            let Some((from, name, value)) = next else {
                return delivered;
            };
            let targets: Vec<Rc<dyn Fn(Value)>> = self
                .members
                .borrow()
                .iter()
                .filter(|member| member.tab != from && member.name == name && member.open.get())
                .map(|member| Rc::clone(&member.on_message))
                .collect();
            for target in targets {
                target(value.clone());
                delivered += 1;
            }
        }
    }

    fn push(&self, from: usize, name: &str, value: Value) {
        self.posted
            .borrow_mut()
            .push_back((from, name.to_owned(), value));
    }
}

struct FakeSource {
    url: String,
    names: Vec<String>,
    on_event: Rc<dyn Fn(SourceEvent)>,
    open: Rc<Cell<bool>>,
}

struct FakeListener {
    event: PageEvent,
    on_notice: Rc<dyn Fn(PageNotice)>,
    active: Rc<Cell<bool>>,
}

struct FakeChannel {
    tab: usize,
    name: String,
    bus: Rc<Bus>,
    open: Rc<Cell<bool>>,
}

impl ChannelPort for FakeChannel {
    fn post(&self, message: &Value) -> bool {
        if !self.open.get() {
            return false;
        }
        self.bus.push(self.tab, &self.name, message.clone());
        true
    }
}

impl Drop for FakeChannel {
    fn drop(&mut self) {
        self.open.set(false);
    }
}

/// One tab of a browser.
pub struct FakeBrowser {
    tab: usize,
    bus: Rc<Bus>,
    hidden: Cell<bool>,
    event_source: Cell<bool>,
    channel: Cell<ChannelSupport>,
    params: RefCell<HashMap<String, String>>,
    randoms: RefCell<VecDeque<f64>>,
    reloads: Cell<u32>,
    warnings: RefCell<Vec<String>>,
    errors: RefCell<Vec<String>>,
    sources: RefCell<Vec<FakeSource>>,
    listeners: RefCell<Vec<FakeListener>>,
    refuse_sources: Cell<bool>,
    refuse_channel: Cell<bool>,
    probes: Cell<u32>,
}

fn event_of(notice: PageNotice) -> PageEvent {
    match notice {
        PageNotice::Visibility { .. } => PageEvent::VisibilityChange,
        PageNotice::BeforeUnload => PageEvent::BeforeUnload,
        PageNotice::Online => PageEvent::Online,
        PageNotice::PageShow { .. } => PageEvent::PageShow,
    }
}

impl FakeBrowser {
    pub fn new(bus: &Rc<Bus>, tab: usize) -> Rc<Self> {
        Rc::new(Self {
            tab,
            bus: Rc::clone(bus),
            hidden: Cell::new(false),
            event_source: Cell::new(true),
            channel: Cell::new(ChannelSupport::Works),
            params: RefCell::default(),
            randoms: RefCell::default(),
            reloads: Cell::new(0),
            warnings: RefCell::default(),
            errors: RefCell::default(),
            sources: RefCell::default(),
            listeners: RefCell::default(),
            refuse_sources: Cell::new(false),
            refuse_channel: Cell::new(false),
            probes: Cell::new(0),
        })
    }

    pub fn set_hidden(&self, hidden: bool) {
        self.hidden.set(hidden);
    }

    pub fn set_event_source(&self, supported: bool) {
        self.event_source.set(supported);
    }

    pub fn set_channel(&self, support: ChannelSupport) {
        self.channel.set(support);
    }

    pub fn set_param(&self, name: &str, value: &str) {
        self.params
            .borrow_mut()
            .insert(name.to_owned(), value.to_owned());
    }

    /// The next calls of `random` give these numbers, then zero.
    pub fn script_random(&self, values: &[f64]) {
        self.randoms.borrow_mut().extend(values.iter().copied());
    }

    pub fn refuse_sources(&self, refuse: bool) {
        self.refuse_sources.set(refuse);
    }

    pub fn refuse_channel(&self, refuse: bool) {
        self.refuse_channel.set(refuse);
    }

    pub fn reloads(&self) -> u32 {
        self.reloads.get()
    }

    pub fn warnings(&self) -> Vec<String> {
        self.warnings.borrow().clone()
    }

    /// The lines of `console.error`, as `what detail`.
    pub fn errors(&self) -> Vec<String> {
        self.errors.borrow().clone()
    }

    pub fn probes(&self) -> u32 {
        self.probes.get()
    }

    /// The URL of every stream ever opened, in order.
    pub fn opened(&self) -> Vec<String> {
        self.sources
            .borrow()
            .iter()
            .map(|source| source.url.clone())
            .collect()
    }

    /// How many streams are open now.
    pub fn open_count(&self) -> usize {
        self.sources
            .borrow()
            .iter()
            .filter(|source| source.open.get())
            .count()
    }

    /// The names that the stream of this index listens for.
    pub fn names_of(&self, index: usize) -> Vec<String> {
        self.sources
            .borrow()
            .get(index)
            .map(|source| source.names.clone())
            .unwrap_or_default()
    }

    /// Whether the stream of this index is still open.
    pub fn is_open(&self, index: usize) -> bool {
        self.sources
            .borrow()
            .get(index)
            .is_some_and(|source| source.open.get())
    }

    /// The kinds of page event that are being listened for.
    pub fn listening(&self) -> Vec<PageEvent> {
        self.listeners
            .borrow()
            .iter()
            .filter(|listener| listener.active.get())
            .map(|listener| listener.event)
            .collect()
    }

    /// What the stream of this index delivers. A stream that was closed delivers nothing, as the
    /// browser's does.
    pub fn emit(&self, index: usize, event: SourceEvent) {
        let target = self
            .sources
            .borrow()
            .get(index)
            .filter(|source| source.open.get())
            .map(|source| Rc::clone(&source.on_event));
        if let Some(target) = target {
            target(event);
        }
    }

    /// The same, for the newest stream.
    pub fn emit_last(&self, event: SourceEvent) {
        let count = self.sources.borrow().len();
        if count > 0 {
            self.emit(count - 1, event);
        }
    }

    /// A named event with data and an id, from the stream of this index.
    pub fn message(&self, index: usize, name: &str, data: &str, last_event_id: &str) {
        self.emit(
            index,
            SourceEvent::Message {
                name: name.to_owned(),
                data: data.to_owned(),
                last_event_id: last_event_id.to_owned(),
            },
        );
    }

    /// The same, from the newest stream.
    pub fn message_last(&self, name: &str, data: &str, last_event_id: &str) {
        self.emit_last(SourceEvent::Message {
            name: name.to_owned(),
            data: data.to_owned(),
            last_event_id: last_event_id.to_owned(),
        });
    }

    /// The index of the newest stream.
    pub fn newest(&self) -> Option<usize> {
        self.sources.borrow().len().checked_sub(1)
    }

    /// A page event happens. The page that is hidden stays hidden until the next one says so.
    pub fn fire(&self, notice: PageNotice) {
        if let PageNotice::Visibility { hidden } = notice {
            self.hidden.set(hidden);
        }
        let kind = event_of(notice);
        let targets: Vec<Rc<dyn Fn(PageNotice)>> = self
            .listeners
            .borrow()
            .iter()
            .filter(|listener| listener.event == kind && listener.active.get())
            .map(|listener| Rc::clone(&listener.on_notice))
            .collect();
        for target in targets {
            target(notice);
        }
    }
}

impl Browser for FakeBrowser {
    fn hidden(&self) -> bool {
        self.hidden.get()
    }

    fn event_source_supported(&self) -> bool {
        self.event_source.get()
    }

    fn probe_channel(&self, _name: &str) -> ChannelSupport {
        self.probes.set(self.probes.get() + 1);
        self.channel.get()
    }

    fn query_param(&self, name: &str) -> Option<String> {
        self.params.borrow().get(name).cloned()
    }

    fn random(&self) -> f64 {
        self.randoms.borrow_mut().pop_front().unwrap_or(0.0)
    }

    fn open_source(
        &self,
        url: &str,
        names: &[&str],
        on_event: Rc<dyn Fn(SourceEvent)>,
    ) -> Result<Box<dyn Any>, String> {
        if self.refuse_sources.get() {
            return Err("the browser refused the stream".to_owned());
        }
        let open = Rc::new(Cell::new(true));
        self.sources.borrow_mut().push(FakeSource {
            url: url.to_owned(),
            names: names.iter().map(|name| (*name).to_owned()).collect(),
            on_event,
            open: Rc::clone(&open),
        });
        Ok(Box::new(Switch(open)))
    }

    fn open_channel(
        &self,
        name: &str,
        on_message: Rc<dyn Fn(Value)>,
    ) -> Result<Box<dyn ChannelPort>, String> {
        if self.refuse_channel.get() {
            return Err("the browser refused the channel".to_owned());
        }
        let open = Rc::new(Cell::new(true));
        self.bus.members.borrow_mut().push(Member {
            tab: self.tab,
            name: name.to_owned(),
            on_message,
            open: Rc::clone(&open),
        });
        Ok(Box::new(FakeChannel {
            tab: self.tab,
            name: name.to_owned(),
            bus: Rc::clone(&self.bus),
            open,
        }))
    }

    fn listen(
        &self,
        event: PageEvent,
        on_notice: Rc<dyn Fn(PageNotice)>,
    ) -> Result<Box<dyn Any>, String> {
        let active = Rc::new(Cell::new(true));
        self.listeners.borrow_mut().push(FakeListener {
            event,
            on_notice,
            active: Rc::clone(&active),
        });
        Ok(Box::new(Switch(active)))
    }

    fn reload(&self) {
        self.reloads.set(self.reloads.get() + 1);
    }

    fn warn(&self, message: &str) {
        self.warnings.borrow_mut().push(message.to_owned());
    }

    fn error(&self, what: &str, detail: &str) {
        self.errors.borrow_mut().push(format!("{what} {detail}"));
    }
}

/// The shell, as the driver left it.
pub struct FakePage {
    pills: RefCell<Vec<Pill>>,
    displays: RefCell<HashMap<Part, String>>,
    no_content_mode: Cell<bool>,
    tabs_hidden: Cell<bool>,
    enabled: Cell<u32>,
    answer: RefCell<String>,
    prompts: RefCell<Vec<String>>,
    config_path: RefCell<Option<String>>,
}

impl FakePage {
    /// A shell as the server sends it: the waiting card shows and the task page is hidden.
    pub fn new() -> Rc<Self> {
        let page = Self {
            pills: RefCell::default(),
            displays: RefCell::default(),
            no_content_mode: Cell::new(false),
            tabs_hidden: Cell::new(false),
            enabled: Cell::new(0),
            answer: RefCell::default(),
            prompts: RefCell::default(),
            config_path: RefCell::default(),
        };
        page.set_display(Part::Content, "none");
        page.set_display(Part::NoContent, "flex");
        Rc::new(page)
    }

    pub fn pills(&self) -> Vec<Pill> {
        self.pills.borrow().clone()
    }

    pub fn last_pill(&self) -> Option<Pill> {
        self.pills.borrow().last().cloned()
    }

    pub fn no_content_mode(&self) -> bool {
        self.no_content_mode.get()
    }

    pub fn tabs_hidden(&self) -> bool {
        self.tabs_hidden.get()
    }

    pub fn enabled(&self) -> u32 {
        self.enabled.get()
    }

    pub fn set_answer(&self, text: &str) {
        *self.answer.borrow_mut() = text.to_owned();
    }

    pub fn prompts(&self) -> Vec<String> {
        self.prompts.borrow().clone()
    }

    pub fn config_path(&self) -> Option<String> {
        self.config_path.borrow().clone()
    }
}

impl Page for FakePage {
    fn show_pill(&self, pill: &Pill) {
        self.pills.borrow_mut().push(pill.clone());
    }

    fn display(&self, part: Part) -> String {
        self.displays
            .borrow()
            .get(&part)
            .cloned()
            .unwrap_or_default()
    }

    fn set_display(&self, part: Part, value: &str) {
        self.displays.borrow_mut().insert(part, value.to_owned());
    }

    fn set_no_content_mode(&self, on: bool) {
        self.no_content_mode.set(on);
    }

    fn hide_task_tabs(&self) {
        self.tabs_hidden.set(true);
    }

    fn enable_inputs(&self) {
        self.enabled.set(self.enabled.get() + 1);
    }

    fn answer_text(&self) -> String {
        self.answer.borrow().clone()
    }

    fn render_prompt(&self, _render: &dyn Render, text: &str) {
        self.prompts.borrow_mut().push(text.to_owned());
    }

    fn set_config_file_path(&self, path: &str) {
        *self.config_path.borrow_mut() = Some(path.to_owned());
    }
}

/// The JSON of one task of the list, with the keys that the server always writes.
pub fn task_json(id: &str, status: &str, remaining: i64) -> Value {
    json!({
        "task_id": id,
        "status": status,
        "prompt": format!("prompt of {id}"),
        "created_at": "2026-01-01T00:00:00",
        "auto_resubmit_timeout": 240,
        "remaining_time": remaining,
        "deadline": null,
        "extends_used": 0,
        "extends_max": 3,
        "feedback_placeholder": null,
        "header_label": null,
        "loop_id": null,
        "loop_objective": null,
        "loop_phase": null,
        "success_criteria": null,
        "iteration_label": null,
    })
}

/// The body of `GET /api/tasks` for these tasks. The server clock reads 1000 s.
pub fn list_body(tasks: &[Value]) -> String {
    let count = u32::try_from(tasks.len()).unwrap_or(u32::MAX);
    json!({
        "success": true,
        "tasks": tasks,
        "stats": {"total": count, "pending": 0, "active": count, "completed": 0, "max": 10},
        "server_time": 1000.0,
    })
    .to_string()
}

/// A page with everything around it made of doubles, and a driver that runs on it.
pub struct World {
    pub ctx: AppCtx,
    pub handles: Handles,
    pub browser: Rc<FakeBrowser>,
    pub page: Rc<FakePage>,
    pub driver: Rc<Driver>,
    pub status: Rc<RecordingStatus>,
    pub tabs: Rc<RecordingTabs>,
    pub hint: Rc<RecordingNewTaskHint>,
    pub translate: Rc<EchoTranslate>,
    pub hooks: Rc<RecordingHooks>,
    pub images: Rc<FakeImages>,
    pub options: Rc<RecordingOptions>,
}

/// What a test may set before the driver starts.
pub struct Setup<'a> {
    pub browser: &'a FakeBrowser,
    pub http: &'a RoutedHttp,
    pub handles: &'a Handles,
}

/// The wall clock of a new world, in milliseconds. It is far enough from zero that the page
/// reads like a real one, and it is the same for every tab, so that the tabs agree on the time.
pub const START_MS: f64 = 1_800_000_000_000.0;

impl World {
    /// A tab that is alone: the config says that no task waits, the list is empty, and the
    /// browser has everything that the page uses.
    pub fn alone() -> Self {
        Self::build(&Bus::new(), 0, |_| {})
    }

    pub fn with(setup: impl FnOnce(Setup<'_>)) -> Self {
        Self::build(&Bus::new(), 0, setup)
    }

    /// A tab on a bus. Call it inside an `Owner`.
    pub fn build(bus: &Rc<Bus>, tab: usize, setup: impl FnOnce(Setup<'_>)) -> Self {
        let (ctx, handles) = AppCtx::for_tests();
        handles.clock.jump_wall(START_MS);
        let browser = FakeBrowser::new(bus, tab);
        let page = FakePage::new();
        let status = Rc::new(RecordingStatus::default());
        let tabs = Rc::new(RecordingTabs::default());
        let hint = Rc::new(RecordingNewTaskHint::default());
        let translate = Rc::new(EchoTranslate::default());
        let hooks = Rc::new(RecordingHooks::default());
        let images = Rc::new(FakeImages::default());
        let options = Rc::new(RecordingOptions::default());
        ctx.update_seams(|seams| {
            seams.status = status.clone();
            seams.tabs = tabs.clone();
            seams.new_task_hint = hint.clone();
            seams.translate = translate.clone();
            seams.images = images.clone();
            seams.options = options.clone();
        });
        ctx.seams().hooks.add(hooks.clone());
        let http = Rc::clone(&handles.http);
        http.answer(CONFIG_URL, 200, r#"{"has_content": false}"#);
        http.answer(
            PROMPTS_URL,
            200,
            r#"{"status": "success", "config": {"frontend_countdown": 120}, "meta": {"config_file": "/home/me/config.toml"}}"#,
        );
        http.answer(TASKS_URL, 200, &list_body(&[]));
        setup(Setup {
            browser: &browser,
            http: &http,
            handles: &handles,
        });
        let driver = Driver::start(ctx, browser.clone(), page.clone());
        Self {
            ctx,
            handles,
            browser,
            page,
            driver,
            status,
            tabs,
            hint,
            translate,
            hooks,
            images,
            options,
        }
    }

    pub fn http(&self) -> &RoutedHttp {
        &self.handles.http
    }

    /// Run every task that can run.
    pub fn settle(&self) {
        self.handles.settle();
    }

    /// Let `ms` pass, one millisecond at a time, so that a timer sees the clock at its own time.
    pub fn advance(&self, ms: u32) {
        for _ in 0..ms {
            self.step();
        }
    }

    fn step(&self) {
        self.handles.clock.advance(1.0);
        self.handles.scheduler.advance(1);
        self.handles.settle();
    }

    /// The line of every call that the hooks saw.
    pub fn hook_calls(&self) -> Vec<String> {
        self.hooks.calls.all()
    }

    /// Whether the tasks of the list are these ids, in order.
    pub fn task_ids(&self) -> Vec<String> {
        self.ctx
            .tasks
            .get_untracked()
            .iter()
            .map(|task| task.task_id.clone())
            .collect()
    }

    /// Make a request to `url` fail, as a stopped server does.
    pub fn go_offline(&self, url: &str) {
        self.http().fail(
            url,
            HttpError::Network {
                url: url.to_owned(),
                reason: "the server is down".to_owned(),
            },
        );
    }
}

/// Let `ms` pass for several tabs together, and carry the messages between them after every
/// millisecond.
pub fn advance_all(bus: &Bus, worlds: &[&World], ms: u32) {
    for _ in 0..ms {
        for world in worlds {
            world.step();
        }
        bus.deliver();
        for world in worlds {
            world.settle();
        }
    }
}
