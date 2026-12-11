//! The notification manager: system notifications, the sound, vibration and the fallbacks.
//!
//! Replaces `static/js/notification-manager.js` and `testNotification` of `app.js`. The other
//! slices reach it through the [`Notifier`] seam: S3 reports new tasks and S4 sends test
//! notifications. The settings dialog (S9) reaches it through [`crate::seams::NotifyControl`], which
//! `control` implements: it applies the settings and keeps the custom sound.
//!
//! The manager reaches the browser through four hosts ([`Hosts`]): the page, the notification
//! machinery, the audio and the in-page card. Tests give it doubles that write one trace, which
//! `tools/golden/js/ui_notify.mjs` records from the old script.
//!
//! One rule of the browser shapes the code. `Notification.requestPermission()` and
//! `AudioContext.resume()` work only when a gesture handler calls them. A method that ends in one
//! of them starts its work when it is called ([`wait::start`]), so a handler may call it.

mod control;
mod deliver;
pub mod hooks;
pub mod notice;
mod permission;
mod plain;
mod sound;
pub mod wait;

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use aiia_ui_core::notify::{self as rules, ChannelResult, Reason};
use aiia_ui_core::status::StatusKind;
use aiia_ui_web::WebError;
use aiia_ui_web::audio::{AudioContext, AudioHost, Buffer, SoundFile, WebAudioHost};
use aiia_ui_web::clock::Clock;
use aiia_ui_web::notify::{
    Level, Page, PageNotice, Permission, System, WebPage, WebSystem, Worker,
};
use aiia_ui_web::spawn::Spawner;
use aiia_ui_web::storage::Store;
use aiia_ui_web::timers::{Scheduler, TimerToken};

use crate::app_ctx::AppCtx;
use crate::seams::{Args, LocalFuture, Notifier, NotifyEvent};
use deliver::Card;
use notice::{NoticeView, WebNoticeView};
use wait::{Promise, start};

pub use aiia_ui_core::sound::Meta as SoundMeta;

/// What `notificationManager.config` holds.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub enabled: bool,
    pub web_enabled: bool,
    pub sound_enabled: bool,
    pub sound_volume: f64,
    pub sound_mute: bool,
    pub auto_request_permission: bool,
    /// Milliseconds that a page notification stays. Zero or less keeps it until the person
    /// closes it.
    pub timeout: f64,
    pub icon: String,
    pub mobile_optimized: bool,
    pub mobile_vibrate: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: true,
            web_enabled: true,
            sound_enabled: true,
            sound_volume: 0.8,
            sound_mute: false,
            auto_request_permission: true,
            timeout: 5000.0,
            icon: "/icons/icon-192.png".to_owned(),
            mobile_optimized: true,
            mobile_vibrate: true,
        }
    }
}

/// The keys that `updateConfig` may carry. A field that is `None` keeps its value. The Bark keys
/// that the settings dialog also sends are not here: the old class stored them and never read
/// them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ConfigUpdate {
    pub enabled: Option<bool>,
    pub web_enabled: Option<bool>,
    pub sound_enabled: Option<bool>,
    pub sound_volume: Option<f64>,
    pub sound_mute: Option<bool>,
    pub auto_request_permission: Option<bool>,
    pub timeout: Option<f64>,
    pub icon: Option<String>,
    pub mobile_optimized: Option<bool>,
    pub mobile_vibrate: Option<bool>,
}

impl Config {
    fn apply(&mut self, update: &ConfigUpdate) {
        fn set<T: Clone>(slot: &mut T, value: &Option<T>) {
            if let Some(value) = value {
                *slot = value.clone();
            }
        }
        set(&mut self.enabled, &update.enabled);
        set(&mut self.web_enabled, &update.web_enabled);
        set(&mut self.sound_enabled, &update.sound_enabled);
        set(&mut self.sound_volume, &update.sound_volume);
        set(&mut self.sound_mute, &update.sound_mute);
        set(
            &mut self.auto_request_permission,
            &update.auto_request_permission,
        );
        set(&mut self.timeout, &update.timeout);
        set(&mut self.icon, &update.icon);
        set(&mut self.mobile_optimized, &update.mobile_optimized);
        set(&mut self.mobile_vibrate, &update.mobile_vibrate);
    }
}

/// The options of one notification that callers pass: the tag that makes a newer notification
/// replace an older one, whether it stays until it is dismissed, and the sound to play. The old
/// class took more keys (`icon`, `badge`, `url`, `data`, `silent`, `onClick`, and any key that
/// the `Notification` constructor knows), and no caller passes them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NoticeOptions {
    /// An empty tag counts as none: the notification then carries `ai-intervention-agent`.
    pub tag: Option<String>,
    pub require_interaction: bool,
    /// The name of the sound. `None` plays the custom sound when there is one, else the default.
    pub sound: Option<String>,
}

impl NoticeOptions {
    pub fn tagged(tag: &str) -> Self {
        Self {
            tag: Some(tag.to_owned()),
            ..Self::default()
        }
    }
}

/// What `getStatus` reports, as far as the settings dialog reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotifyStatus {
    pub supported: bool,
    pub permission: Permission,
    pub service_worker_registered: bool,
    /// `audioContext.state`, as the browser writes it. `None` when the page has no context.
    pub audio_state: Option<String>,
}

/// Why a chosen sound was not kept. [`SoundError::code`] is the word that the settings dialog maps
/// to a message.
#[derive(Debug, Clone, PartialEq)]
pub enum SoundError {
    InvalidMime {
        mime: String,
    },
    TooLarge {
        size: f64,
        max_bytes: f64,
    },
    ReadFailed,
    /// The file does not decode. `detail` is the message of the decoder when a trial decode
    /// failed, and `None` when the sound failed after it was stored.
    DecodeFailed {
        detail: Option<String>,
    },
    DurationTooLong {
        duration: f64,
        max_duration: f64,
    },
    /// The browser refused the write, because the quota is used up or storage is blocked. The old
    /// page also returned the message of the browser. A [`Store`] does not carry it, and no
    /// caller reads it.
    StorageFailed,
}

impl SoundError {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::InvalidMime { .. } => "invalid_mime",
            Self::TooLarge { .. } => "too_large",
            Self::ReadFailed => "read_failed",
            Self::DecodeFailed { .. } => "decode_failed",
            Self::DurationTooLong { .. } => "duration_too_long",
            Self::StorageFailed => "storage_failed",
        }
    }
}

/// A sound that was kept: what the record holds besides the bytes.
#[derive(Debug, Clone, PartialEq)]
pub struct SavedSound {
    pub meta: SoundMeta,
    pub uploaded_at: f64,
}

/// What `notifyNewTasks` answers when it told the user.
#[derive(Debug, Clone, PartialEq)]
pub struct Dispatched {
    pub title: String,
    pub message: String,
    pub count: f64,
    pub task_ids: Vec<String>,
}

/// The browser, as the manager reaches it.
#[derive(Clone)]
pub struct Hosts {
    pub page: Rc<dyn Page>,
    pub system: Rc<dyn System>,
    pub audio: Rc<dyn AudioHost>,
    pub view: Rc<dyn NoticeView>,
}

impl Hosts {
    /// The browser of the page.
    pub fn web() -> Self {
        Self {
            page: Rc::new(WebPage),
            system: Rc::new(WebSystem),
            audio: Rc::new(WebAudioHost),
            view: Rc::new(WebNoticeView),
        }
    }
}

/// The text of what a browser call threw.
fn message_of(error: &WebError) -> String {
    match error {
        WebError::Js(message) => message.clone(),
        other => other.to_string(),
    }
}

struct LastFallback {
    seq: u32,
    reason: Reason,
    hint: String,
}

#[derive(Default)]
struct TitleFlash {
    /// `_titleFlashOriginalTitle`: the title to bring back, while a flash is on.
    original: Option<String>,
    token: Option<TimerToken>,
}

#[derive(Default)]
struct AudioState {
    context: Option<Rc<dyn AudioContext>>,
    /// `audioBuffers`: `default` and `custom`.
    buffers: HashMap<String, Rc<dyn Buffer>>,
    /// The chime that plays when the context runs and the file did not load.
    synth: Option<Rc<dyn Buffer>>,
    state_watched: bool,
    state_guard: Option<Box<dyn Any>>,
    /// The listeners that unlock a locked context. Set while they are on.
    unlock: Option<Vec<Box<dyn Any>>>,
}

/// The one-shot timers that have not fired. Dropping the set cancels them.
#[derive(Default)]
struct Pending(Vec<(Rc<Cell<bool>>, TimerToken)>);

impl Pending {
    fn add(&mut self, fired: Rc<Cell<bool>>, token: TimerToken) {
        self.0.retain(|(fired, _)| !fired.get());
        self.0.push((fired, token));
    }
}

struct State {
    permission: Permission,
    config: Config,
    init: Option<Promise<()>>,
    permission_request: Option<Promise<bool>>,
    /// The three listeners that ask for permission on the first gesture. Set while they are on.
    auto_listeners: Option<Vec<Box<dyn Any>>>,
    /// `watchPermission` has been armed.
    permission_watched: bool,
    /// Focus / visibility / permission-event / Permissions-API guards.
    permission_watch_guards: Option<Vec<Box<dyn Any>>>,
    /// Click handlers on the permission bar, wired once per bar element.
    permission_bar_wired: Option<Vec<Box<dyn Any>>>,
    /// Last kind shown by the bar (`enable` / `blocked` / `none`).
    permission_hint_shown: String,
    /// The person dismissed the current kind until it changes or the page reloads.
    permission_hint_dismissed: bool,
    worker: Option<Rc<dyn Worker>>,
    audio: AudioState,
    fallback_seq: u32,
    last_fallback: Option<LastFallback>,
    title_flash: TitleFlash,
    page_notices: Vec<Rc<dyn PageNotice>>,
    cards: Vec<Rc<Card>>,
    timers: Pending,
}

pub(crate) struct Inner {
    hosts: Hosts,
    ctx: AppCtx,
    store: Rc<dyn Store>,
    clock: Rc<dyn Clock>,
    scheduler: Rc<dyn Scheduler>,
    spawner: Rc<dyn Spawner>,
    /// `Notification` is in the window.
    supported: bool,
    /// Cleared when the page is torn down. Work that is still waiting then does nothing, because
    /// the context behind the seams is gone.
    alive: Cell<bool>,
    state: RefCell<State>,
}

impl Inner {
    fn new(ctx: AppCtx, hosts: Hosts) -> Rc<Self> {
        let supported = hosts.system.supported();
        let permission = if supported {
            hosts.system.permission()
        } else {
            Permission::Denied
        };
        Rc::new(Self {
            store: ctx.local(),
            clock: ctx.clock(),
            scheduler: ctx.scheduler(),
            spawner: ctx.spawner(),
            hosts,
            ctx,
            supported,
            alive: Cell::new(true),
            state: RefCell::new(State {
                permission,
                config: Config::default(),
                init: None,
                permission_request: None,
                auto_listeners: None,
                permission_watched: false,
                permission_watch_guards: None,
                permission_bar_wired: None,
                permission_hint_shown: "none".to_owned(),
                permission_hint_dismissed: false,
                worker: None,
                audio: AudioState::default(),
                fallback_seq: 0,
                last_fallback: None,
                title_flash: TitleFlash::default(),
                page_notices: Vec::new(),
                cards: Vec::new(),
                timers: Pending::default(),
            }),
        })
    }

    /// `setTimeout(task, ms)`. The timer is cancelled when the manager shuts down, and the task
    /// does nothing if the page is gone when it runs.
    fn later(self: &Rc<Self>, ms: u32, task: impl FnOnce(&Rc<Inner>) + 'static) {
        if !self.live() {
            return;
        }
        let fired = Rc::new(Cell::new(false));
        let flag = Rc::clone(&fired);
        let weak = Rc::downgrade(self);
        let token = self.scheduler.after(
            ms,
            Box::new(move || {
                flag.set(true);
                if let Some(inner) = weak.upgrade().filter(|inner| inner.live()) {
                    task(&inner);
                }
            }),
        );
        self.state.borrow_mut().timers.add(fired, token);
    }

    fn live(&self) -> bool {
        self.alive.get()
    }

    fn config(&self) -> Config {
        self.state.borrow().config.clone()
    }

    fn warn(&self, message: &str, detail: Option<&str>) {
        self.hosts.page.log(Level::Warn, message, detail);
    }

    fn log_error(&self, message: &str, detail: Option<&str>) {
        self.hosts.page.log(Level::Error, message, detail);
    }

    /// `showStatus(message, kind)`.
    fn status(&self, message: &str, kind: StatusKind) {
        if self.live() {
            self.ctx.seams().status.status(message, kind);
        }
    }

    /// `window.AIIA_I18N.t(key, args)`: the text in the language on screen, or the key.
    fn translate(&self, key: &str, args: Option<&Args>) -> String {
        if self.live() {
            self.ctx.seams().translate.t(key, args)
        } else {
            key.to_owned()
        }
    }

    /// `tOrFallback(key, args, fallback)`: the translation, unless the table had no entry and a
    /// fallback sentence was given.
    fn text_or(&self, key: &str, args: Option<&Args>, fallback: Option<&str>) -> String {
        let text = self.translate(key, args);
        rules::text_or(&text, key, fallback).to_owned()
    }

    /// Shut down: stop the work that waits for the page, let go of every listener and timer, and
    /// take the cards out of the page.
    fn shut_down(&self) {
        self.alive.set(false);
        let mut state = self.state.borrow_mut();
        let auto = state.auto_listeners.take();
        let watch = state.permission_watch_guards.take();
        let bar = state.permission_bar_wired.take();
        state.permission_watched = false;
        let unlock = state.audio.unlock.take();
        let watching = state.audio.state_guard.take();
        let flash = state.title_flash.token.take();
        let notices = std::mem::take(&mut state.page_notices);
        let timers = std::mem::take(&mut state.timers);
        let cards = std::mem::take(&mut state.cards);
        drop(state);
        // Dropped after the borrow ends, so that a guard may use the manager as it goes.
        for card in &cards {
            card.remove();
        }
        drop((
            auto, watch, bar, unlock, watching, flash, notices, timers, cards,
        ));
    }
}

/// Dropping it shuts the manager down. The context keeps it until the page is torn down.
pub struct Shutdown(Rc<Inner>);

impl Drop for Shutdown {
    fn drop(&mut self) {
        hooks::set_running(None);
        self.0.shut_down();
    }
}

/// The manager. Clones share one manager.
#[derive(Clone)]
pub struct Notifications {
    inner: Rc<Inner>,
}

impl Notifications {
    pub fn new(ctx: AppCtx, hosts: Hosts) -> Self {
        Self {
            inner: Inner::new(ctx, hosts),
        }
    }

    /// The guard that shuts the manager down. Give it to [`AppCtx::keep`].
    pub fn shutdown_guard(&self) -> Shutdown {
        Shutdown(Rc::clone(&self.inner))
    }

    /// `showNotification(title, message, options)`: whether a notification was shown. When it
    /// could not be, a fallback has spoken.
    pub fn show_notification(
        &self,
        title: &str,
        message: &str,
        options: &NoticeOptions,
    ) -> LocalFuture<bool> {
        let inner = Rc::clone(&self.inner);
        let (title, message, options) = (title.to_owned(), message.to_owned(), options.clone());
        let promise = start(&*self.inner.spawner, async move {
            inner.show_notification(title, message, options).await
        });
        Box::pin(promise.wait())
    }

    /// `notifyNewTasks(event)`. `None` when the event says nothing to tell.
    pub fn notify_new_tasks(
        &self,
        count: f64,
        task_ids: &[String],
        summary: &str,
    ) -> LocalFuture<Option<Dispatched>> {
        let inner = Rc::clone(&self.inner);
        let (ids, summary) = (task_ids.to_vec(), summary.to_owned());
        let promise = start(&*self.inner.spawner, async move {
            inner.notify_new_tasks(count, ids, summary).await
        });
        Box::pin(promise.wait())
    }

    /// `testNotification`: send the test notification and say through the status line how it went.
    pub fn run_test(&self) {
        let inner = Rc::clone(&self.inner);
        let _ = start(&*self.inner.spawner, async move { inner.run_test().await });
    }
}

impl Notifier for Notifications {
    fn init(&self) -> LocalFuture<()> {
        Box::pin(self.inner.init().wait())
    }

    fn dispatch(&self, event: &NotifyEvent) {
        let inner = Rc::clone(&self.inner);
        match event {
            NotifyEvent::NewTasks {
                count,
                task_ids,
                summary,
            } => {
                let ids: Vec<String> = task_ids.iter().map(ToString::to_string).collect();
                let (count, summary) = (*count, summary.clone());
                let _ = start(&*self.inner.spawner, async move {
                    inner.notify_new_tasks(count, ids, summary).await
                });
            }
            NotifyEvent::Message { title, message } => {
                let (title, message) = (title.clone(), message.clone());
                let _ = start(&*self.inner.spawner, async move {
                    inner.send(title, message, NoticeOptions::default()).await
                });
            }
        }
    }

    fn send(
        &self,
        title: &str,
        message: &str,
        options: &NoticeOptions,
    ) -> LocalFuture<Vec<ChannelResult>> {
        let inner = Rc::clone(&self.inner);
        let (title, message, options) = (title.to_owned(), message.to_owned(), options.clone());
        let promise = start(&*self.inner.spawner, async move {
            inner.send(title, message, options).await
        });
        Box::pin(promise.wait())
    }

    fn run_test(&self) {
        Notifications::run_test(self);
    }

    fn update_config(&self, update: &ConfigUpdate) {
        self.inner.update_config(update);
    }

    fn status(&self) -> NotifyStatus {
        self.inner.report()
    }

    fn request_permission(&self) -> LocalFuture<bool> {
        self.inner.request_permission(true)
    }

    fn play_sound(&self, name: Option<&str>) -> LocalFuture<bool> {
        let inner = Rc::clone(&self.inner);
        let name = name.map(ToOwned::to_owned);
        let promise = start(&*self.inner.spawner, async move {
            inner.play_sound(name, 0).await
        });
        Box::pin(promise.wait())
    }

    fn custom_sound_meta(&self) -> Option<SoundMeta> {
        self.inner.custom_sound_meta()
    }

    fn save_custom_sound(
        &self,
        file: Rc<dyn SoundFile>,
    ) -> LocalFuture<Result<SavedSound, SoundError>> {
        let inner = Rc::clone(&self.inner);
        let promise = start(&*self.inner.spawner, async move {
            inner.save_custom_sound(file).await
        });
        Box::pin(promise.wait())
    }

    fn clear_custom_sound(&self) {
        self.inner.clear_custom_sound();
    }
}

/// The entry of the slice in [`crate::registry`]. It makes the notification manager and hands it
/// to the other slices through the [`Notifier`] seam and, for the settings dialog, through the
/// [`crate::seams::NotifyControl`] seam. It starts the iOS hint.
///
/// The manager starts when the settings are applied, as `app.js` has it:
/// `settingsApplied.then(() => notificationManager.init())`. `init` binds the listeners that ask
/// for permission, and they must know whether the person turned that off. The gate that tells it
/// is in the `settings_applied` seam of slice S9, whose `init` runs after this one. So the task
/// that waits looks the seam up when it runs, not now.
pub fn init(ctx: &AppCtx) {
    let manager = Notifications::new(*ctx, Hosts::web());
    ctx.keep(manager.shutdown_guard());
    hooks::set_running(Some(manager.clone()));
    let (notifier, control) = (manager.clone(), manager.clone());
    ctx.update_seams(|seams| {
        seams.notifier = Rc::new(notifier);
        seams.notify_control = Rc::new(control);
    });
    start_after_settings(ctx, &manager);
    crate::ios_hint::init(ctx);
}

/// Wait for the settings to be applied, and then start the manager. The gate opens whether the
/// first reading worked or not, so the manager starts in both cases.
fn start_after_settings(ctx: &AppCtx, manager: &Notifications) {
    let (ctx, inner) = (*ctx, Rc::clone(&manager.inner));
    let _ = start(&*manager.inner.spawner, async move {
        if !inner.live() {
            return;
        }
        let applied = ctx.seams().settings_applied.wait();
        applied.await;
        if inner.live() {
            let _ = inner.init();
        }
    });
}

/// Doubles for the browser, and a manager that runs on them.
pub mod doubles {
    use aiia_ui_web::audio::doubles::FakeAudioHost;
    use aiia_ui_web::notify::doubles::{FakePage, FakeSystem, Trace};

    use super::notice::doubles::FakeNoticeView;
    use super::*;

    /// The fakes behind a [`Hosts`], for a test to set and to play.
    pub struct Fakes {
        pub trace: Trace,
        pub page: Rc<FakePage>,
        pub system: Rc<FakeSystem>,
        pub audio: Rc<FakeAudioHost>,
        pub view: Rc<FakeNoticeView>,
    }

    impl Fakes {
        pub fn new() -> Self {
            Self::with_trace(Trace::default())
        }

        /// Fakes that write to a trace that the caller shares with its own doubles.
        pub fn with_trace(trace: Trace) -> Self {
            Self {
                page: Rc::new(FakePage::new(trace.clone())),
                system: Rc::new(FakeSystem::new(trace.clone())),
                audio: Rc::new(FakeAudioHost::new(trace.clone())),
                view: Rc::new(FakeNoticeView::new(trace.clone())),
                trace,
            }
        }

        pub fn hosts(&self) -> Hosts {
            Hosts {
                page: self.page.clone(),
                system: self.system.clone(),
                audio: self.audio.clone(),
                view: self.view.clone(),
            }
        }
    }

    impl Default for Fakes {
        fn default() -> Self {
            Self::new()
        }
    }
}
