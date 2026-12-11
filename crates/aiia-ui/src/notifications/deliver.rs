//! Telling the user: the system notification, the page notification, the fallbacks and the log of
//! what fell back. Replaces `init`, `registerServiceWorker`, `showNotification`,
//! `showSystemNotification`, `sendNotification`, `notifyNewTasks`, `showFallbackNotification`,
//! `flashTitle`, `showInPageNotification`, `recordFallbackEvent` and the pruning of the log, and
//! `testNotification` of `app.js`.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use aiia_ui_core::fallback_log;
use aiia_ui_core::notify::{
    self as rules, Channel, ChannelResult, DEFAULT_TITLE, NEW_TASKS_TAG, Reason, Wording,
};
use aiia_ui_core::status::StatusKind;
use aiia_ui_web::WebError;
use aiia_ui_web::notify::{PageNotice, Permission, SystemNotice, Worker};
use futures_util::future::join;
use serde_json::{Map, Value, json};

use super::notice::Notice;
use super::sound::VIBRATION;
use super::wait::{Promise, millis, start};
use super::{
    ConfigUpdate, Dispatched, Inner, LastFallback, NoticeOptions, NotifyStatus, message_of,
};

/// The tag of a notification that no caller tagged.
const DEFAULT_TAG: &str = "ai-intervention-agent";

/// How often the title flashes, and how many steps one flash has: three flashes, each a change to
/// the message and a change back.
const TITLE_STEP_MS: u32 = 1000;
const TITLE_STEPS: u32 = 6;

/// How long the card stays when the page has no hint of its own for new tasks.
const HINT_CARD_MS: f64 = 3000.0;

/// The card slides in 10 ms after it is added, so that the browser has painted it at its start.
const SLIDE_IN_DELAY_MS: u32 = 10;
/// The card is taken out of the page when its slide out is over.
const SLIDE_OUT_MS: u32 = 300;

impl Inner {
    /// `init()`. The first call starts the work and every call gives the same promise.
    pub(super) fn init(self: &Rc<Self>) -> Promise<()> {
        if let Some(init) = self.state.borrow().init.clone() {
            return init;
        }
        let inner = Rc::clone(self);
        let init = start(&*self.spawner, async move {
            inner.sync_permission();
            if inner.supported {
                inner.bind_auto_permission_request();
                inner.watch_permission();
            }
            inner.register_service_worker().await;
            Rc::clone(&inner).init_audio().await;
            inner.render_permission_hint();
        });
        self.state.borrow_mut().init = Some(init.clone());
        init
    }

    /// `registerServiceWorker`: the registration, made once.
    pub(super) async fn register_service_worker(&self) -> Option<Rc<dyn Worker>> {
        if !(self.hosts.system.has_worker_api() && self.hosts.page.secure_context() == Some(true)) {
            return None;
        }
        if let Some(worker) = self.state.borrow().worker.clone() {
            return Some(worker);
        }
        match self.hosts.system.register_worker().await {
            Ok(worker) => {
                self.state.borrow_mut().worker = Some(Rc::clone(&worker));
                Some(worker)
            }
            Err(error) => {
                self.warn(
                    "Notification service worker registration failed:",
                    Some(&message_of(&error)),
                );
                None
            }
        }
    }

    /// `updateConfig`.
    pub(super) fn update_config(self: &Rc<Self>, update: &ConfigUpdate) {
        self.state.borrow_mut().config.apply(update);
        self.sync_permission();
        self.bind_auto_permission_request();
        self.render_permission_hint();
    }

    /// `getStatus`.
    pub(super) fn report(&self) -> NotifyStatus {
        let state = self.state.borrow();
        NotifyStatus {
            supported: self.supported,
            permission: state.permission,
            service_worker_registered: state.worker.is_some(),
            audio_state: state.audio.context.as_ref().map(|context| context.state()),
        }
    }

    /// `showNotification`: whether a notification was shown. A notification that could not be
    /// shown goes to [`Inner::fallback`], which says why.
    pub(super) async fn show_notification(
        self: Rc<Self>,
        title: String,
        message: String,
        options: NoticeOptions,
    ) -> bool {
        let config = self.config();
        if !config.enabled || !config.web_enabled {
            return false;
        }
        if !self.supported {
            self.fallback(&title, &message, Reason::Unsupported);
            return false;
        }
        if self.insecure() {
            // A page opened over plain HTTP from another machine counts as insecure, and the
            // browser shows no system notification there.
            self.fallback(&title, &message, Reason::InsecureContext);
            return false;
        }

        self.sync_permission();
        if self.permission() != Permission::Granted {
            if !config.auto_request_permission {
                self.fallback(&title, &message, Reason::PermissionDisabled);
                return false;
            }
            let active = self.hosts.page.user_active() == Some(true);
            if !self.request_permission(!active).await {
                let reason = if self.permission() == Permission::Denied {
                    Reason::PermissionDenied
                } else {
                    Reason::PermissionDefault
                };
                self.fallback(&title, &message, reason);
                return false;
            }
        }

        let tag = options
            .tag
            .filter(|tag| !tag.is_empty())
            .unwrap_or_else(|| DEFAULT_TAG.to_owned());
        let notice = SystemNotice {
            title: title.clone(),
            body: message.clone(),
            icon: self.config().icon,
            tag,
            require_interaction: options.require_interaction,
            silent: false,
            url: self.hosts.page.href(),
        };
        if self.show_system_notification(&notice).await {
            return true;
        }
        self.fallback(&title, &message, Reason::SystemNotificationFailed);
        false
    }

    /// `showSystemNotification`: through the service worker when there is one, else as a page
    /// `Notification`.
    async fn show_system_notification(self: &Rc<Self>, notice: &SystemNotice) -> bool {
        // An embedded webview of this kind takes a notification from the worker and shows nothing.
        let skip_worker = rules::is_electron_host(&self.hosts.page.user_agent());
        let worker = if skip_worker {
            None
        } else {
            self.register_service_worker().await
        };
        if let Some(worker) = worker {
            let shown = async {
                worker.show(notice).await?;
                Ok::<bool, WebError>(worker.is_displayed(&notice.tag).await)
            }
            .await;
            match shown {
                Ok(true) => return true,
                Ok(false) => self.warn(
                    "Service worker notification was silently dropped (likely an embedded webview host); falling back to page Notification",
                    None,
                ),
                Err(error) => self.warn(
                    "Failed to show notification via service worker; falling back to page Notification:",
                    Some(&message_of(&error)),
                ),
            }
        }
        self.show_page_notification(notice)
    }

    /// `new Notification(title, options)`, closed after the timeout of the config and focusing the
    /// page when it is clicked.
    fn show_page_notification(self: &Rc<Self>, notice: &SystemNotice) -> bool {
        // The click handler closes the notification that it belongs to. A weak pointer keeps the
        // notification from owning itself through the handler.
        let opened: Rc<RefCell<Option<Weak<dyn PageNotice>>>> = Rc::default();
        let page = Rc::clone(&self.hosts.page);
        let clicked = Rc::clone(&opened);
        let on_click: Rc<dyn Fn()> = Rc::new(move || {
            page.focus_window();
            if let Some(notification) = clicked.borrow().as_ref().and_then(Weak::upgrade) {
                notification.close();
            }
        });
        let notification = match self.hosts.system.open(notice, on_click) {
            Ok(notification) => notification,
            Err(error) => {
                self.log_error(
                    "Page Notification creation failed:",
                    Some(&message_of(&error)),
                );
                return false;
            }
        };
        *opened.borrow_mut() = Some(Rc::downgrade(&notification));

        let config = self.config();
        if config.timeout > 0.0 {
            let closing = Rc::clone(&notification);
            self.later(millis(config.timeout), move |_| closing.close());
        }
        {
            let mut state = self.state.borrow_mut();
            state.page_notices.retain(|kept| !kept.is_closed());
            state.page_notices.push(Rc::clone(&notification));
        }

        if config.mobile_vibrate && self.hosts.page.can_vibrate() {
            // The notification is on screen already, and a vibration that throws still ends the
            // call as a failure. The old code does the same.
            if let Err(error) = self.hosts.page.vibrate(&VIBRATION) {
                self.log_error(
                    "Page Notification creation failed:",
                    Some(&message_of(&error)),
                );
                return false;
            }
        }
        true
    }

    /// `sendNotification`: a web notification and a sound, started in this order, each as far as
    /// its config allows. The answer lists the channels that were tried.
    pub(super) async fn send(
        self: Rc<Self>,
        title: String,
        message: String,
        options: NoticeOptions,
    ) -> Vec<ChannelResult> {
        let config = self.config();
        let before = self.state.borrow().fallback_seq;
        let sound_name = options.sound.clone();
        let web = async {
            if !config.web_enabled {
                return None;
            }
            let shown = Rc::clone(&self)
                .show_notification(title, message, options)
                .await;
            let mut entry = ChannelResult::new(Channel::Web, shown);
            // When the notification failed and a fallback spoke during this call, say why.
            let state = self.state.borrow();
            if !shown
                && let Some(fallback) = state.last_fallback.as_ref().filter(|f| f.seq > before)
            {
                entry.reason = Some(fallback.reason);
                if !fallback.hint.is_empty() {
                    entry.hint = Some(fallback.hint.clone());
                }
            }
            Some(entry)
        };
        let sound = async {
            if !config.sound_enabled {
                return None;
            }
            let played = Rc::clone(&self).play_sound(sound_name, 0).await;
            Some(ChannelResult::new(Channel::Sound, played))
        };
        let (web, sound) = join(web, sound).await;
        web.into_iter().chain(sound).collect()
    }

    /// `notifyNewTasks`: tell the user that tasks arrived, and play the sound. `None` when the
    /// event announces nothing or the manager is off.
    pub(super) async fn notify_new_tasks(
        self: Rc<Self>,
        count: f64,
        task_ids: Vec<String>,
        summary: String,
    ) -> Option<Dispatched> {
        let tasks = rules::new_tasks(count, &task_ids)?;
        if !self.config().enabled {
            return None;
        }
        // The old class took the title from the event, and the only sender never sets one.
        let title = DEFAULT_TITLE.to_owned();
        // Strip on the UI side so the wasm bundle need not carry `fancy-regex`. Keep the raw
        // summary for the 100-code-point ellipsis gate inside `summarize_plain`.
        let plain = super::plain::strip_markdown(&summary);
        let wording = tasks.wording_plain(&summary, &plain);
        let english = wording.english();
        let message = match &wording {
            Wording::Summary(text) => text.clone(),
            Wording::Named(id) => {
                let mut args = Map::new();
                args.insert("id".to_owned(), json!(id));
                self.text_or("notify.newTask", Some(&args), Some(&english))
            }
            Wording::Counted(count) => {
                let mut args = Map::new();
                args.insert("count".to_owned(), rules::json_number(*count));
                self.text_or("page.noContent.newTasks", Some(&args), Some(&english))
            }
        };

        if self.hosts.page.is_away() {
            let options = NoticeOptions::tagged(NEW_TASKS_TAG);
            Rc::clone(&self)
                .show_notification(title.clone(), message.clone(), options)
                .await;
        } else {
            let shown = self.live() && self.ctx.seams().new_task_hint.visual(tasks.count as usize);
            if !shown {
                self.show_in_page(&title, &message, Some(HINT_CARD_MS));
            }
        }

        // No sound by name: the custom one when there is one, the built-in one otherwise.
        Rc::clone(&self).play_sound(None, 0).await;

        Some(Dispatched {
            title,
            message,
            count: tasks.count,
            task_ids: tasks.ids,
        })
    }

    /// `testNotification` of `app.js`.
    pub(super) async fn run_test(self: Rc<Self>) {
        let title = self.translate("status.testNotifyTitle", None);
        let body = self.translate("status.testNotifyBody", None);
        let results = Rc::clone(&self)
            .send(title, body, NoticeOptions::tagged("test-notification"))
            .await;
        let outcome = rules::describe_test_result(&results);
        if outcome.ok {
            let text = self.translate("status.testNotifySent", None);
            self.status(&text, StatusKind::Success);
        } else {
            let text = if outcome.hint.is_empty() {
                self.translate("status.testNotifyNotShown", None)
            } else {
                outcome.hint
            };
            self.status(&text, StatusKind::Error);
        }
    }

    /// `showFallbackNotification`: the notification could not be shown as a system notification, so
    /// the page says it in a toast and in the title, and keeps a record.
    fn fallback(self: &Rc<Self>, title: &str, message: &str, reason: Reason) {
        let hint = reason
            .hint_key()
            .map(|key| self.text_or(key, None, None))
            .unwrap_or_default();
        let text = rules::fallback_text(title, message, &hint);
        {
            let mut state = self.state.borrow_mut();
            state.fallback_seq += 1;
            state.last_fallback = Some(LastFallback {
                seq: state.fallback_seq,
                reason,
                hint: text.hint.clone(),
            });
        }
        self.status(&text.toast, StatusKind::Warning);
        self.flash_title(title);
        if !self.supported
            || self.permission() == Permission::Denied
            || reason == Reason::InsecureContext
        {
            self.show_in_page(title, message, None);
        }
        self.record_fallback_event(
            "notification",
            fallback_log::notification_data(title, message, reason.code()),
        );
    }

    /// `clearTitleFlash`. `inside_timer` is set when the interval itself calls it: a timer must
    /// not be dropped from its own callback, so the drop waits until the callback has returned.
    fn clear_title_flash(&self, inside_timer: bool) {
        let (token, original) = {
            let mut state = self.state.borrow_mut();
            (
                state.title_flash.token.take(),
                state.title_flash.original.take(),
            )
        };
        if let Some(token) = token {
            if inside_timer {
                self.spawner.spawn(Box::pin(async move { drop(token) }));
            } else {
                drop(token);
            }
        }
        if let Some(original) = original {
            self.hosts.page.set_title(&original);
        }
    }

    /// `flashTitle`: show the text of `notify.titleFlash` in the title and bring the title back,
    /// three times.
    fn flash_title(self: &Rc<Self>, message: &str) {
        self.clear_title_flash(false);
        if !self.live() {
            return;
        }
        self.state.borrow_mut().title_flash.original = Some(self.hosts.page.title());

        let weak = Rc::downgrade(self);
        let message = message.to_owned();
        let steps = Cell::new(0u32);
        let token = self.scheduler.every(
            TITLE_STEP_MS,
            Box::new(move || {
                let Some(inner) = weak.upgrade().filter(|inner| inner.live()) else {
                    return;
                };
                let original = inner.state.borrow().title_flash.original.clone();
                let next = if steps.get().is_multiple_of(2) {
                    let mut args = Map::new();
                    args.insert("message".to_owned(), json!(message));
                    inner.text_or("notify.titleFlash", Some(&args), None)
                } else {
                    original.unwrap_or_else(|| inner.hosts.page.title())
                };
                inner.hosts.page.set_title(&next);
                steps.set(steps.get() + 1);
                if steps.get() >= TITLE_STEPS {
                    inner.clear_title_flash(true);
                }
            }),
        );
        self.state.borrow_mut().title_flash.token = Some(token);
    }

    /// `showInPageNotification`: a card at the top right. `timeout` is the time it stays, and the
    /// timeout of the config when it is `None`.
    fn show_in_page(self: &Rc<Self>, title: &str, message: &str, timeout: Option<f64>) {
        if !self.live() {
            return;
        }
        let card = Rc::new(Card::default());
        let label = self.translate("page.closeNotification", None);
        let weak = Rc::downgrade(self);
        let closing = Rc::clone(&card);
        let on_close: Rc<dyn Fn()> = Rc::new(move || {
            if let Some(inner) = weak.upgrade() {
                inner.close_card(&closing);
            }
        });
        let Some(notice) = self.hosts.view.open(title, message, &label, on_close) else {
            return;
        };
        *card.notice.borrow_mut() = Some(Rc::clone(&notice));
        self.state.borrow_mut().cards.push(Rc::clone(&card));

        notice.set_style("transform", "translateX(100%)");
        notice.set_style("transition", "all 0.3s ease-out");
        let sliding = Rc::clone(&notice);
        self.later(SLIDE_IN_DELAY_MS, move |_| {
            sliding.set_style("transform", "translateX(0)");
        });

        let stay = rules::in_page_timeout_ms(timeout.unwrap_or(self.config().timeout));
        if stay > 0.0 {
            self.later(millis(stay), move |inner| {
                if !card.auto_close_cancelled.get() {
                    inner.close_card(&card);
                }
            });
        }
    }

    /// `closeNotification` of the card: slide out, then take it out of the page. Closing twice
    /// does nothing.
    fn close_card(self: &Rc<Self>, card: &Rc<Card>) {
        if card.closing.replace(true) {
            return;
        }
        card.auto_close_cancelled.set(true);
        let Some(notice) = card.notice.borrow().clone() else {
            return;
        };
        notice.set_style("transform", "translateX(100%)");
        notice.set_style("opacity", "0");
        let gone = Rc::clone(card);
        self.later(SLIDE_OUT_MS, move |inner| {
            gone.remove();
            inner
                .state
                .borrow_mut()
                .cards
                .retain(|kept| !Rc::ptr_eq(kept, &gone));
        });
    }

    /// `recordFallbackEvent`: keep a record of what fell back, in `localStorage`, for a week and
    /// for at most 50 entries.
    pub(super) fn record_fallback_event(&self, kind: &str, data: Value) {
        let now = self.clock.now_ms();
        let event = fallback_log::event(
            kind,
            data,
            now,
            &self.hosts.page.user_agent(),
            &self.hosts.page.href(),
        );
        let stored = self.store.get(fallback_log::KEY);
        let written = fallback_log::record(stored.as_deref(), &event, now)
            .ok()
            .is_some_and(|text| self.store.set(fallback_log::KEY, &text));
        if written {
            let current = self.store.get(fallback_log::KEY);
            if let Some(warning) = fallback_log::size_warning(current.as_deref()) {
                self.warn(&warning, None);
            }
        } else {
            self.warn("Cannot record fallback event:", None);
            self.prune_fallback_events(now);
        }
    }

    /// `cleanupLocalStorage`: keep the last day and 20 entries, or clear the record when it cannot
    /// be read or written.
    fn prune_fallback_events(&self, now: f64) {
        let stored = self.store.get(fallback_log::KEY);
        let pruned = fallback_log::prune(stored.as_deref(), now)
            .ok()
            .is_some_and(|text| self.store.set(fallback_log::KEY, &text));
        if !pruned {
            self.log_error("localStorage pruning failed:", None);
            if !self.store.remove(fallback_log::KEY) {
                self.log_error("Cannot clear localStorage:", None);
            }
        }
    }
}

/// The in-page card of one call, and what its timers need to know.
#[derive(Default)]
pub(super) struct Card {
    notice: RefCell<Option<Rc<dyn Notice>>>,
    /// `closeStarted`.
    closing: Cell<bool>,
    /// `clearTimeout(autoCloseTimerId)`: the timer of the auto close stays, and does nothing when
    /// this is set.
    auto_close_cancelled: Cell<bool>,
}

impl Card {
    /// Take the card out of the page now, and let go of its listeners.
    pub(super) fn remove(&self) {
        if let Some(notice) = self.notice.borrow_mut().take() {
            notice.detach();
        }
    }
}
