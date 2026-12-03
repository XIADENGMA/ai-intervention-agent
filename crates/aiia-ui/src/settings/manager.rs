//! The manager of the settings dialog: `SettingsManager` of `settings-manager.js`.
//!
//! The rules (what is stored, what is sent, what a box does to the settings) are in
//! [`aiia_ui_core::settings_rules`] and replay recordings of the old script. This file is the
//! sequence around them: the order of the requests, the queues that keep the last value, the
//! epochs that stop an old answer from overwriting a newer edit, and the opening and closing of
//! the dialog.
//!
//! An `async` function of the old script runs up to its first `await` as soon as it is called, so
//! a request goes out in the click that caused it. [`Manager::start`] keeps that: it polls the
//! future once at once and gives it to the spawner only if it is still waiting.

use std::cell::{Cell, RefCell};
use std::future::Future;
use std::rc::{Rc, Weak};
use std::task::{Context, Poll, Waker};

use aiia_ui_core::i18n::{Params, interpolate_mustache};
use aiia_ui_core::jscompat::{self, JsValue};
use aiia_ui_core::settings_rules::dialog::{self, Wrap};
use aiia_ui_core::settings_rules::status::{self, Env as StatusEnv};
use aiia_ui_core::settings_rules::{
    BARK_OPTIONS, BarkOption, BarkValue, Change, CountdownBox, Edit, FeedbackConfig, FeedbackReset,
    FeedbackSave, FeedbackUpdate, FlagKey, Focus, Notice, Order, PRESET_LABEL_MAX,
    PRESET_PHASE_MAX, PromptKind, ResetDefaults, STORAGE_KEY, Say, Settings, SyncOutcome,
    bark_test_failed, bark_test_outcome, change_for_input, countdown_box, feedback_reset_outcome,
    feedback_save_notice, feedback_save_outcome, followups_from_boxes, leave_condition_box,
    list_view, load_feedback, mode_box, presets_from_boxes, sync_notice, sync_outcome,
};
use aiia_ui_core::status::StatusKind;
use aiia_ui_web::dom::TrustedHtml;
use aiia_ui_web::http::{Body, HttpError, HttpRequest, HttpResponse};
use aiia_ui_web::spawn::LocalTask;
use aiia_ui_web::timers::TimerToken;
use futures_util::FutureExt;
use futures_util::future::{LocalBoxFuture, Shared};
use leptos::prelude::Set;
use serde_json::{Map, Value, json};

use super::page::{
    BoxField, Event, FieldTexts, KeyInfo, RowEvent, RowSync, RowValue, SettingsPage,
};
use crate::app_ctx::AppCtx;
use crate::i18n::SwitchEvent;
use crate::seams::{Args, LocalFuture, PickedFile, SettingsApplied, SoundSave};

/// How long after a save the page ignores the echo of the server, in milliseconds.
pub const ECHO_WINDOW_MS: u32 = 5000;

/// The wait before the first control of the dialog takes the focus, in milliseconds.
const FOCUS_DELAY_MS: u32 = 50;

/// The quiet time before typing in the reply settings is saved, in milliseconds.
pub const FEEDBACK_DEBOUNCE_MS: u32 = 800;

/// How long the copy button says that it copied, in milliseconds.
const COPY_FEEDBACK_MS: u32 = 1500;

const OPEN_BUTTON: &str = "open-config-file-btn";
const OPEN_CONFIG_STATUS: &str = "open-config-file-status";
const CONFIG_PATH: &str = "config-file-path";
const BASE_ITEM: &str = "bark-base-url-status-item";
const BASE_MESSAGE: &str = "bark-base-url-status-message";
const BASE_SUGGESTION: &str = "bark-base-url-status-suggestion";
const BASE_COPY: &str = "bark-base-url-copy-btn";
const KEY_INPUT: &str = "bark-device-key";
const KEY_TOGGLE: &str = "bark-device-key-toggle";
const SOUND_INPUT: &str = "custom-sound-input";
const SOUND_TEST: &str = "custom-sound-test";
const SOUND_CLEAR: &str = "custom-sound-clear";
const SOUND_STATUS: &str = "custom-sound-status";

// The sentences that stand in for a translation that is missing. Each is the text of
// `settings-manager.js`, byte for byte.
pub(super) const RESET_CONFIRM: &str = "Reset the notification settings to their defaults? Bark is switched off, but its Device Key and server address are kept. Reply settings stay as they are. This browser's custom sound is removed. The settings live on the server, so other browsers and the VS Code panel get the change too.";
pub(super) const RESET_FEEDBACK_CONFIRM: &str = "Reset the reply settings to their defaults? This covers the auto-reply countdown and text, the wording from the 2nd auto-reply and what happens after the last sentence, the text added to every reply, and the different text for some questions. It also resets three settings that this page does not show: the maximum wait, the skill folders and the local image folders. Every open page and VS Code panel gets the change.";
pub(super) const REMOTE_BLOCKED: &str =
    "For safety, you can open the file in an editor only on the computer that runs the service.";
pub(super) const NO_EDITOR_AVAILABLE: &str = "No editor is available.";
pub(super) const NO_SUPPORTED_EDITOR: &str = "No supported editor found (Cursor, VS Code, Sublime and others). Install one and add its command line tool to PATH.";
pub(super) const OPENING: &str = "Opening\u{2026}";
pub(super) const OPEN_FAILED: &str = "Could not open the config file.";
pub(super) const OPENED_WITH: &str = "Opened with {editor}.";
pub(super) const BASE_OK: &str = "Your phone can open this page from the push ({url}).";
pub(super) const BASE_LOOPBACK: &str = "The link in the push points to this computer ({url}). A phone would open itself, so the link fails.";
pub(super) const BASE_UNREACHABLE: &str =
    "No address that your phone can reach was found. The push will have no link.";
pub(super) const BASE_SUGGEST_LAN: &str = "Put the address below in web_ui.external_base_url, or set network_security.bind_interface to 0.0.0.0 or this computer's LAN IP.";
pub(super) const BASE_SUGGEST_NO_LAN: &str = "No usable LAN address was found. You may be offline, or a VPN blocks the network. Set web_ui.external_base_url to an address your phone can reach, for example https://ai.example.com.";

/// The init of the manager that several callers may wait for.
type Flight = Shared<LocalBoxFuture<'static, ()>>;

/// A one-way flag that a future can wait for. It stands for `window.__aiiaNotificationSettingsApplied`.
#[derive(Clone, Default)]
pub struct Gate(Rc<GateInner>);

#[derive(Default)]
struct GateInner {
    open: Cell<bool>,
    wakers: RefCell<Vec<Waker>>,
}

impl Gate {
    /// Let every waiter go, now and later.
    pub fn open(&self) {
        self.0.open.set(true);
        let wakers = std::mem::take(&mut *self.0.wakers.borrow_mut());
        for waker in wakers {
            waker.wake();
        }
    }
}

struct GateWait(Rc<GateInner>);

impl Future for GateWait {
    type Output = ();

    fn poll(self: std::pin::Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if self.0.open.get() {
            return Poll::Ready(());
        }
        self.0.wakers.borrow_mut().push(cx.waker().clone());
        Poll::Pending
    }
}

impl SettingsApplied for Gate {
    fn is_applied(&self) -> bool {
        self.0.open.get()
    }

    fn wait(&self) -> LocalFuture<()> {
        Box::pin(GateWait(Rc::clone(&self.0)))
    }
}

/// Everything that the old object kept in `this._...`.
struct State {
    /// `this.settings`.
    settings: Settings,
    /// `this.feedbackConfig`.
    feedback: FeedbackConfig,
    /// `this.initialized`.
    initialized: bool,
    /// `this._eventListenersInitialized`.
    listeners_wired: bool,
    /// `this._settingsEscHandler !== null`: the keys are being listened to.
    keys_attached: bool,
    /// `this._settingsEditEpoch`.
    settings_edit_epoch: u64,
    /// `this._backendSyncPromise !== null`.
    sync_running: bool,
    /// `this._pendingBackendSyncSettings`.
    pending_sync: Option<Settings>,
    /// `this._feedbackConfigSavePromise`.
    feedback_flight: Option<Flight>,
    /// `this._pendingFeedbackConfigUpdates`.
    pending_feedback: Option<Map<String, Value>>,
    /// `this._feedbackConfigDebounceTimer`.
    debounce: Option<TimerToken>,
    /// `this._pendingDebouncedFeedbackConfigUpdates`.
    pending_debounced: Option<Map<String, Value>>,
    /// `this._feedbackConfigSaveEpoch`.
    feedback_save_epoch: u64,
    /// `this._feedbackConfigEditEpoch`.
    feedback_edit_epoch: u64,
    /// `this._languagePersistPromise !== null`.
    language_running: bool,
    /// `this._pendingLanguagePreference`.
    pending_language: Option<String>,
    /// `typeof this._renderBarkBaseUrlStatus === "function"`.
    base_url_ready: bool,
    /// The timer that puts the label of the copy button back.
    copy_label: Option<TimerToken>,
    /// The timer that moves the focus into the dialog.
    focus_timer: Option<TimerToken>,
}

/// `SettingsManager`.
pub struct Manager {
    ctx: AppCtx,
    page: Rc<dyn SettingsPage>,
    me: Weak<Manager>,
    state: RefCell<State>,
    /// `this._initPromise`.
    init_flight: RefCell<Option<Flight>>,
    gate: Gate,
}

/// The message of an error of the HTTP service, as `error.message` of the old script.
fn error_message(error: &HttpError) -> String {
    match error {
        HttpError::Network { reason, .. } | HttpError::Body { reason, .. } => reason.clone(),
        other => other.to_string(),
    }
}

/// The arguments of a message, as the translation seam takes them.
fn args_of(params: &Params) -> Args {
    fn json_of(value: &JsValue) -> Value {
        match value {
            JsValue::Undefined | JsValue::Null => Value::Null,
            JsValue::Bool(flag) => Value::Bool(*flag),
            JsValue::Number(number) => jscompat::json_number(*number),
            JsValue::String(text) => Value::String(text.clone()),
            JsValue::Array(items) => Value::Array(items.iter().map(json_of).collect()),
            JsValue::Object => Value::Object(Map::new()),
        }
    }
    params
        .iter()
        .map(|(name, value)| (name.clone(), json_of(value)))
        .collect()
}

/// `value.name`, for a value that is an object. Anything else has no property.
fn prop<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    value.as_object().and_then(|map| map.get(name))
}

/// What `console` prints for a value that the script passes as an argument, as far as a line of
/// text can say it: nothing there is `undefined`, a text is itself, and anything else is its JSON.
fn console_text(value: Option<&Value>) -> String {
    match value {
        None => "undefined".to_owned(),
        Some(Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
    }
}

/// The message of the `TypeError` that Chrome throws when the old script reads a property of a
/// `null` answer: `result.status` when the answer was ok, and `result.message` when it was not.
fn null_read(response_ok: bool) -> String {
    let name = if response_ok { "status" } else { "message" };
    format!("Cannot read properties of null (reading '{name}')")
}

/// `Boolean(value.name)`.
fn truthy(value: &Value, name: &str) -> bool {
    prop(value, name).is_some_and(|found| JsValue::from(found).is_truthy())
}

/// `String(value.name || fallback)`.
fn text_or(value: &Value, name: &str, fallback: &str) -> String {
    match prop(value, name) {
        Some(found) if JsValue::from(found).is_truthy() => JsValue::from(found).to_js_string(),
        _ => fallback.to_owned(),
    }
}

impl Manager {
    pub fn new(ctx: AppCtx, page: Rc<dyn SettingsPage>) -> Rc<Self> {
        Rc::new_cyclic(|me| Self {
            ctx,
            page,
            me: me.clone(),
            state: RefCell::new(State {
                settings: Settings::default(),
                feedback: FeedbackConfig::default(),
                initialized: false,
                listeners_wired: false,
                keys_attached: false,
                settings_edit_epoch: 0,
                sync_running: false,
                pending_sync: None,
                feedback_flight: None,
                pending_feedback: None,
                debounce: None,
                pending_debounced: None,
                feedback_save_epoch: 0,
                feedback_edit_epoch: 0,
                language_running: false,
                pending_language: None,
                base_url_ready: false,
                copy_label: None,
                focus_timer: None,
            }),
            init_flight: RefCell::new(None),
            gate: Gate::default(),
        })
    }

    /// The gate that opens when the first reading of the settings is over.
    pub fn gate(&self) -> Gate {
        self.gate.clone()
    }

    /// `this.settings`.
    pub fn settings(&self) -> Settings {
        self.state.borrow().settings.clone()
    }

    /// `this.feedbackConfig`.
    pub fn feedback_config(&self) -> FeedbackConfig {
        self.state.borrow().feedback.clone()
    }

    /// `this.initialized`.
    pub fn is_initialized(&self) -> bool {
        self.state.borrow().initialized
    }

    /// Whether the dialog is open, as far as the manager knows.
    pub fn is_open(&self) -> bool {
        self.state.borrow().keys_attached
    }

    // --- small helpers

    /// Run `task` as an `async` function of the old script runs: up to its first wait now, and the
    /// rest when the spawner polls it.
    fn start(&self, task: impl Future<Output = ()> + 'static) {
        let mut task: LocalTask = Box::pin(task);
        let mut context = Context::from_waker(Waker::noop());
        if task.as_mut().poll(&mut context).is_pending() {
            self.ctx.spawner().spawn(task);
        }
    }

    /// `_tl`: the translation, or `fallback` when the key has none.
    fn tl(&self, key: &str, fallback: &str) -> String {
        let text = self.ctx.seams().translate.t(key, None);
        if text.is_empty() || text == key {
            fallback.to_owned()
        } else {
            text
        }
    }

    /// `t(key)`.
    fn say(&self, key: &str) -> String {
        self.ctx.seams().translate.t(key, None)
    }

    /// `t(key, { name: value })`.
    fn say_with(&self, key: &str, args: &[(&str, &str)]) -> String {
        let args: Args = args
            .iter()
            .map(|(name, value)| ((*name).to_owned(), Value::String((*value).to_owned())))
            .collect();
        self.say_args(key, &args)
    }

    /// `t(key, params)`. The catalog of the page is a stopgap that gives back the stored text
    /// with its fillers still in it, so the fillers `{{name}}` are filled here, as the old `t`
    /// fills them. A catalog that renders them leaves nothing for this pass to fill.
    fn say_args(&self, key: &str, args: &Args) -> String {
        let text = self.ctx.seams().translate.t(key, Some(args));
        let params: Params = args
            .iter()
            .map(|(name, value)| (name.clone(), JsValue::from(value)))
            .collect();
        interpolate_mustache(&text, Some(&params))
    }

    fn show_status(&self, message: &str, kind: StatusKind) {
        self.ctx.seams().status.status(message, kind);
    }

    /// `showStatus(t(...), level)` for a line that the rules worded.
    fn notice(&self, notice: &Notice) {
        let text = match &notice.say {
            Say::Text(text) => text.clone(),
            Say::Key { key, params } if params.is_empty() => self.say(key),
            Say::Key { key, params } => self.say_args(key, &args_of(params)),
        };
        let kind = StatusKind::parse(notice.level.as_str()).unwrap_or(StatusKind::Info);
        self.show_status(&text, kind);
    }

    /// `_suppressConfigChangedEchoIfAvailable()`.
    fn suppress_echo(&self) {
        self.ctx.seams().config_echo.suppress(ECHO_WINDOW_MS);
    }

    /// A request, and the message of the error when it did not get an answer.
    async fn send(&self, request: HttpRequest) -> Result<HttpResponse, String> {
        let http = self.ctx.http();
        http.send(request)
            .await
            .map_err(|error| error_message(&error))
    }

    /// `JSON.parse`, with the message of the browser for a text that is no JSON.
    fn parse(&self, text: &str) -> Result<Value, String> {
        jscompat::parse_json(text).map_err(|error| {
            self.page
                .json_error(text)
                .unwrap_or_else(|| error.to_string())
        })
    }

    fn json_post(&self, url: &str, body: String) -> HttpRequest {
        HttpRequest::post(url)
            .with_header("Content-Type", "application/json")
            .with_body(Body::Json(body))
    }

    fn set_settings(&self, settings: Settings) {
        self.state.borrow_mut().settings = settings.clone();
        // A signal that is gone means that the page is gone: there is nothing to mirror to.
        let _ = self.ctx.settings.try_set(settings);
    }

    // --- loading and saving

    /// `init`. Callers that come while it runs wait for the same run.
    pub fn init(self: &Rc<Self>) -> LocalBoxFuture<'static, ()> {
        if self.state.borrow().initialized {
            return std::future::ready(()).boxed_local();
        }
        if let Some(flight) = self.init_flight.borrow().clone() {
            return flight.boxed_local();
        }
        let me = Rc::clone(self);
        let flight = async move {
            let settings = me.load_settings().await;
            me.set_settings(settings);
            let feedback = me.load_feedback_config().await;
            me.state.borrow_mut().feedback = feedback;
            me.init_event_listeners();
            me.init_open_config_file_button();
            me.init_bark_base_url_status();
            me.state.borrow_mut().initialized = true;
            // `finally { this._initPromise = null; }`
            me.init_flight.borrow_mut().take();
        }
        .boxed_local()
        .shared();
        *self.init_flight.borrow_mut() = Some(flight.clone());
        flight.boxed_local()
    }

    /// What `app.js` does at start: `init()`, then `applySettings({ syncBackend: false })`, then
    /// the gate opens for the notification manager and the task list.
    pub fn boot(self: &Rc<Self>) {
        let me = Rc::clone(self);
        self.start(async move {
            me.init().await;
            me.apply_settings(false);
            me.gate.open();
        });
    }

    /// `loadSettings`: the server first, then the copy in the browser, then the defaults.
    async fn load_settings(&self) -> Settings {
        let mut server = None;
        match self
            .send(HttpRequest::get("/api/get-notification-config"))
            .await
        {
            Ok(response) if response.ok() => match self.parse(&response.body) {
                Ok(value) => {
                    // Reading `status` of `null`, or `enabled` of a missing `config`, throws in
                    // the old script, and the catch warns the same way as for a failed call.
                    if let Some(message) = Settings::server_read_error(&value) {
                        self.page.warn(&format!(
                            "Load settings from server failed; falling back to localStorage: {message}"
                        ));
                    }
                    server = Some(value);
                }
                Err(message) => self.page.warn(&format!(
                    "Load settings from server failed; falling back to localStorage: {message}"
                )),
            },
            Ok(_) => {}
            Err(message) => self.page.warn(&format!(
                "Load settings from server failed; falling back to localStorage: {message}"
            )),
        }
        let stored = self.ctx.local().get(STORAGE_KEY);
        // The old script reads the saved copy only when the server gave no settings, and a copy
        // that is no JSON is a warning there.
        let from_server = server.as_ref().and_then(Settings::from_answer).is_some();
        if !from_server
            && let Some(text) = stored.as_deref().filter(|text| !text.is_empty())
            && let Err(message) = self.parse(text)
        {
            self.page
                .warn(&format!("Load settings failed; using defaults: {message}"));
        }
        Settings::load(server.as_ref(), stored.as_deref())
    }

    /// `saveSettings`.
    fn save_settings(&self) {
        let text = self.state.borrow().settings.storage_text();
        if !self.ctx.local().set(STORAGE_KEY, &text) {
            self.page.error("Save settings failed");
        }
    }

    /// `updateSetting`: bump the epoch, store the value, save, apply and send.
    fn update_setting(self: &Rc<Self>, edit: &Edit) {
        let settings = {
            let mut state = self.state.borrow_mut();
            state.settings_edit_epoch += 1;
            state.settings.apply_edit(edit);
            state.settings.clone()
        };
        let _ = self.ctx.settings.try_set(settings);
        self.save_settings();
        self.apply_settings(true);
    }

    /// `applySettings`.
    pub fn apply_settings(self: &Rc<Self>, sync_backend: bool) {
        let config = self.settings().notification_config();
        self.ctx.seams().notify_control.update_config(&config);
        if sync_backend {
            self.sync_config_to_backend();
        }
    }

    /// `syncConfigToBackend`: keep the newest settings and make sure that one run is saving. A
    /// run that is in the middle of a request takes the newest settings when it is done.
    pub fn sync_config_to_backend(self: &Rc<Self>) {
        let snapshot = self.settings();
        let begin = {
            let mut state = self.state.borrow_mut();
            state.pending_sync = Some(snapshot);
            !std::mem::replace(&mut state.sync_running, true)
        };
        if begin {
            let me = Rc::clone(self);
            self.start(async move { me.drain_sync_queue().await });
        }
    }

    /// `_drainBackendConfigSyncQueue`.
    async fn drain_sync_queue(self: Rc<Self>) {
        let mut last = SyncOutcome {
            ok: true,
            persisted: true,
        };
        loop {
            let next = self.state.borrow_mut().pending_sync.take();
            let Some(snapshot) = next else { break };
            last = self.post_notification_config(&snapshot).await;
        }
        self.state.borrow_mut().sync_running = false;
        if let Some(notice) = sync_notice(last) {
            self.notice(&notice);
        }
    }

    /// `_postNotificationConfigToBackend`.
    async fn post_notification_config(&self, snapshot: &Settings) -> SyncOutcome {
        self.suppress_echo();
        let request = self.json_post("/api/update-notification-config", snapshot.backend_text());
        match self.send(request).await {
            Err(message) => {
                self.page.error(&format!(
                    "Sync notification config to server failed: {message}"
                ));
                SyncOutcome::FAILED
            }
            Ok(response) => match self.parse(&response.body) {
                Ok(value) => {
                    let outcome = sync_outcome(response.ok(), Some(&value));
                    if value.is_null() {
                        // `result.status` of null throws, and the catch logs it.
                        self.page.error(&format!(
                            "Sync notification config to server failed: {}",
                            null_read(response.ok())
                        ));
                    } else if !outcome.ok {
                        self.page.warn(&format!(
                            "Sync notification config to server failed: {}",
                            console_text(prop(&value, "message"))
                        ));
                    }
                    outcome
                }
                Err(message) => {
                    self.page.error(&format!(
                        "Sync notification config to server failed: {message}"
                    ));
                    SyncOutcome::FAILED
                }
            },
        }
    }

    // --- the boxes of the notification settings

    /// `updateUI`.
    pub fn update_ui(&self) {
        let settings = self.settings();
        let page = &self.page;
        page.set_checked("notification-enabled", settings.enabled);
        page.set_checked("web-notification-enabled", settings.web_enabled);
        page.set_checked("auto-request-permission", settings.auto_request_permission);
        page.set_checked("sound-notification-enabled", settings.sound_enabled);
        page.set_checked("sound-mute", settings.sound_mute);
        let volume = jscompat::number_to_string(settings.sound_volume);
        page.set_value("sound-volume", &volume);
        page.set_text_of_first(".volume-value", &format!("{volume}%"));
        page.set_checked("mobile-vibrate", settings.mobile_vibrate);
        self.show_language_choice();
        page.set_checked("bark-notification-enabled", settings.bark_enabled);
        page.set_value("bark-url", &settings.bark_url);
        page.set_value(KEY_INPUT, &settings.bark_device_key);
        page.set_value("bark-icon", &settings.bark_icon);
        page.set_value("bark-action", &settings.bark_action);
        self.sync_bark_link_fields_visibility(&settings.bark_action);
        page.set_value("bark-url-template", &settings.bark_url_template);
        for option in &BARK_OPTIONS {
            self.show_bark_option(option);
        }
        self.sync_bark_volume_visibility(&settings.bark.level);
        self.sync_bark_fields_visibility(settings.bark_enabled);
    }

    /// The language box shows the saved preference, `auto` included. `AIIA_CONFIG_LANG` is what
    /// the template wrote at load, and the language hook keeps it current, so a reopened dialog
    /// shows the last switch. A saved value that the box does not offer falls back to the language
    /// on screen, or to `auto` when that is not offered either.
    fn show_language_choice(&self) {
        if !self.page.has("language-select") {
            return;
        }
        let saved = self
            .page
            .config_lang()
            .filter(|lang| !lang.is_empty())
            .unwrap_or_else(|| "auto".to_owned());
        let offered = self.page.options("language-select");
        if offered.is_empty() || offered.contains(&saved) {
            self.page.set_value("language-select", &saved);
        } else {
            let current = self.ctx.seams().translate.lang().code().to_owned();
            let shown = if offered.contains(&current) {
                current
            } else {
                "auto".to_owned()
            };
            self.page.set_value("language-select", &shown);
        }
    }

    /// `_showBarkOption`: a box shows what the page kept.
    fn show_bark_option(&self, option: &BarkOption) {
        let kept = self.state.borrow().settings.bark.get(option.field);
        if option.flag {
            self.page
                .set_checked(option.id, matches!(kept, BarkValue::Flag(true)));
        } else {
            self.page.set_value(option.id, &kept.display());
        }
    }

    /// The link to open and the check that a phone can reach this page matter only when a tap
    /// opens a link.
    fn sync_bark_link_fields_visibility(&self, action: &str) {
        self.page.set_hidden("bark-link-fields", action != "url");
    }

    fn sync_bark_fields_visibility(&self, enabled: bool) {
        if !self.page.has("bark-settings-fields") {
            return;
        }
        self.page.set_hidden("bark-settings-fields", !enabled);
        if !enabled {
            self.set_bark_device_key_revealed(false);
        }
    }

    /// The volume applies to the Critical level only, so its box is shown only then.
    fn sync_bark_volume_visibility(&self, level: &str) {
        self.page
            .set_hidden("bark-volume-item", level != "critical");
    }

    /// `_setBarkDeviceKeyRevealed`.
    fn set_bark_device_key_revealed(&self, revealed: bool) {
        self.page.set_attr(
            KEY_INPUT,
            "type",
            Some(if revealed { "text" } else { "password" }),
        );
        if !self.page.has(KEY_TOGGLE) {
            return;
        }
        let (key, fallback) = if revealed {
            ("settings.barkDeviceKeyHide", "Hide Device Key")
        } else {
            ("settings.barkDeviceKeyShow", "Show Device Key")
        };
        let label = self.tl(key, fallback);
        let page = &self.page;
        page.set_attr(
            KEY_TOGGLE,
            "data-state",
            Some(if revealed { "shown" } else { "hidden" }),
        );
        page.set_attr(KEY_TOGGLE, "data-i18n-title", Some(key));
        page.set_attr(KEY_TOGGLE, "data-i18n-aria-label", Some(key));
        page.set_attr(KEY_TOGGLE, "title", Some(&label));
        page.set_attr(KEY_TOGGLE, "aria-label", Some(&label));
    }

    fn toggle_device_key(&self) {
        let hidden = self
            .page
            .attr(KEY_INPUT, "type")
            .is_some_and(|kind| kind.eq_ignore_ascii_case("password"));
        self.set_bark_device_key_revealed(hidden);
    }

    /// The `change` handler of the document, for the boxes of the dialog.
    fn on_change(self: &Rc<Self>, id: &str, checked: bool, value: &str) {
        match change_for_input(id, checked, value) {
            Change::Ignored => {}
            Change::Refused { warning } => {
                if let Some(option) = aiia_ui_core::settings_rules::option_by_id(id) {
                    self.show_bark_option(option);
                }
                if let Some(notice) = warning {
                    self.notice(&notice);
                }
            }
            Change::Store { edit, rewrite } => {
                match &edit {
                    Edit::Flag(FlagKey::BarkEnabled, on) => self.sync_bark_fields_visibility(*on),
                    Edit::BarkAction(action) => self.sync_bark_link_fields_visibility(action),
                    _ => {}
                }
                if let Some(text) = rewrite {
                    self.page.set_value(id, &text);
                }
                self.update_setting(&edit);
                match &edit {
                    Edit::SoundVolume(_) => {
                        self.page
                            .set_text_of_first(".volume-value", &format!("{value}%"));
                    }
                    Edit::Bark(_, BarkValue::Text(level)) if id == "bark-level" => {
                        self.sync_bark_volume_visibility(level);
                    }
                    _ => {}
                }
            }
        }
    }

    // --- the notification check

    /// `updateStatus`: the four rows under "Notification check".
    pub fn update_status(&self) {
        let control = self.ctx.seams().notify_control;
        let audio = control.audio_state();
        let origin = self.page.origin();
        let env = StatusEnv {
            supported: control.is_supported(),
            permission: control.permission(),
            audio: audio.as_deref(),
            secure: self.page.secure_context(),
            origin: &origin,
        };
        let rows = status::rows(&env, &|key, args| {
            if args.is_empty() {
                self.say(key)
            } else {
                self.say_with(key, args)
            }
        });
        self.page
            .set_html("browser-support-status", &TrustedHtml::new(rows.browser));
        self.page.set_html(
            "notification-permission-status",
            &TrustedHtml::new(rows.permission),
        );
        self.page
            .set_html("audio-status", &TrustedHtml::new(rows.audio));
        self.page.set_html(
            "notification-secure-context-status",
            &TrustedHtml::new(rows.secure),
        );
    }

    // --- opening and closing

    /// `showSettings`.
    pub fn show_settings(self: &Rc<Self>) {
        let me = Rc::clone(self);
        if self.state.borrow().initialized {
            self.open_panel();
            self.start(async move { me.refresh_after_open().await });
        } else {
            self.start(async move {
                me.init().await;
                me.open_panel();
                me.refresh_after_open().await;
            });
        }
    }

    /// The part of `showSettings` that comes before its first request.
    fn open_panel(self: &Rc<Self>) {
        let was_open = self.state.borrow().keys_attached;
        if !was_open {
            self.page.remember_focus();
        }
        if !self.page.show_panel() {
            return;
        }
        if !was_open {
            self.state.borrow_mut().keys_attached = true;
            self.page.listen_keys(true);
        }
        let has_first = self.page.find_first_control();
        if !was_open && has_first {
            let me = self.me.clone();
            let token = self.ctx.scheduler().after(
                FOCUS_DELAY_MS,
                Box::new(move || {
                    if let Some(manager) = me.upgrade() {
                        manager.page.focus_first_control();
                    }
                }),
            );
            self.state.borrow_mut().focus_timer = Some(token);
        }
    }

    /// The rest of `showSettings`: read both settings again, and show what came, unless the person
    /// changed something while the requests were on their way.
    async fn refresh_after_open(self: Rc<Self>) {
        let update_settings = self.refresh_settings_for_open().await;
        let update_feedback = self.refresh_feedback_for_open().await;
        if update_settings {
            self.update_ui();
        }
        if update_feedback {
            self.update_feedback_ui();
        }
        self.update_status();
    }

    /// `_refreshSettingsForOpen`.
    async fn refresh_settings_for_open(&self) -> bool {
        let epoch = self.state.borrow().settings_edit_epoch;
        let next = self.load_settings().await;
        if epoch != self.state.borrow().settings_edit_epoch {
            return false;
        }
        self.set_settings(next);
        true
    }

    /// `_refreshFeedbackConfigForOpen`.
    async fn refresh_feedback_for_open(&self) -> bool {
        let epoch = self.state.borrow().feedback_edit_epoch;
        let next = self.load_feedback_config().await;
        if epoch != self.state.borrow().feedback_edit_epoch {
            return false;
        }
        self.state.borrow_mut().feedback = next;
        true
    }

    /// `hideSettings`.
    pub fn hide_settings(&self) {
        self.page.hide_panel();
        let attached = std::mem::replace(&mut self.state.borrow_mut().keys_attached, false);
        if attached {
            self.page.listen_keys(false);
        }
        self.set_bark_device_key_revealed(false);
        self.page.restore_focus();
    }

    /// The keys while the dialog is open: Escape closes it and Tab stays inside it. The answer
    /// asks the page to cancel the key.
    fn on_key(&self, key: &KeyInfo) -> bool {
        // While an input method composes a word, Escape cancels the composition and Tab moves
        // among its candidates. Neither is meant for the dialog.
        if dialog::is_composing_key(key.is_composing, key.key_code) {
            return false;
        }
        if key.key == "Escape" {
            self.hide_settings();
            return false;
        }
        if key.key != "Tab" {
            return false;
        }
        let (ring, active) = self.page.tab_ring();
        match dialog::trap_tab(&ring, active, key.shift) {
            Wrap::Stay => false,
            Wrap::ToFirst => {
                self.page.focus_ring_end(true);
                true
            }
            Wrap::ToLast => {
                self.page.focus_ring_end(false);
                true
            }
        }
    }

    // --- the buttons

    /// `testNotification`.
    async fn test_notification(self: Rc<Self>) {
        let control = self.ctx.seams().notify_control;
        let title = self.say("notify.testTitle");
        let body = self.say("notify.testBody");
        match control.send_test(&title, &body).await {
            Ok(outcome) if outcome.ok => {
                self.show_status(&self.say("status.testNotifySent"), StatusKind::Success);
            }
            Ok(outcome) => {
                let text = outcome
                    .hint
                    .filter(|hint| !hint.is_empty())
                    .unwrap_or_else(|| self.say("status.testNotifyNotShown"));
                self.show_status(&text, StatusKind::Error);
            }
            Err(message) => {
                self.page
                    .error(&format!("Test notification failed: {message}"));
                let text = format!("{}: {message}", self.say("status.testNotifyFailed"));
                self.show_status(&text, StatusKind::Error);
            }
        }
    }

    /// `testBarkNotification`.
    async fn test_bark(self: Rc<Self>) {
        let test = match self.settings().bark_test() {
            Ok(test) => test,
            Err(notice) => {
                self.notice(&notice);
                return;
            }
        };
        self.notice(&test.sending);
        let request = self.json_post("/api/test-bark", Value::Object(test.body).to_string());
        let outcome = match self.send(request).await {
            Err(reason) => {
                self.page
                    .error(&format!("Bark test notification failed: {reason}"));
                bark_test_failed(&reason)
            }
            Ok(response) => match self.parse(&response.body) {
                Err(reason) => {
                    // The old script read the answer with `response.json()`, and the toast shows
                    // the message of that error. Chrome puts a prefix in front of the message of
                    // `JSON.parse`, so the page asks the browser for the message of `json()`.
                    let reason = self
                        .page
                        .response_json_error(&response.body)
                        .await
                        .unwrap_or(reason);
                    self.page
                        .error(&format!("Bark test notification failed: {reason}"));
                    bark_test_failed(&reason)
                }
                Ok(body) => {
                    if body.is_null() {
                        // `result.status` of null throws, and the catch logs it.
                        self.page.error(&format!(
                            "Bark test notification failed: {}",
                            null_read(response.ok())
                        ));
                    } else if !(response.ok()
                        && prop(&body, "status") == Some(&Value::String("success".to_owned())))
                    {
                        self.page
                            .error(&format!("Bark notification send failed: {body}"));
                    }
                    bark_test_outcome(response.ok(), &body)
                }
            },
        };
        self.notice(&outcome);
    }

    /// `resetSettings`.
    pub fn reset_settings(self: &Rc<Self>) {
        let message = self.tl("settings.resetConfirm", RESET_CONFIRM);
        if !self.page.confirm(&message) {
            return;
        }
        // The Device Key comes from the phone and the push URL may be a server of one's own, so
        // a reset keeps both. Bark itself goes back to off.
        let kept = self.settings();
        self.set_settings(Settings::after_reset(Some(&kept)));
        self.save_settings();
        self.update_ui();
        self.apply_settings(true);
        self.ctx.seams().notify_control.clear_custom_sound();
        self.refresh_custom_sound();
    }

    // --- the custom sound

    /// `refresh` of `_wireCustomSoundControls`: show the sound that this browser keeps.
    fn refresh_custom_sound(&self) {
        let page = &self.page;
        if !(page.has(SOUND_INPUT)
            && page.has(SOUND_TEST)
            && page.has(SOUND_CLEAR)
            && page.has(SOUND_STATUS))
        {
            return;
        }
        match self.ctx.seams().notify_control.custom_sound() {
            Some(meta) => {
                let size = if meta.size.is_nan() { 0.0 } else { meta.size };
                let kb = jscompat::number_to_string(jscompat::math_round(size / 1024.0));
                page.set_attr(SOUND_STATUS, "data-i18n", None);
                page.set_text(SOUND_STATUS, &format!("{} ({kb} KB)", meta.name));
                page.set_attr(SOUND_STATUS, "data-status", Some("uploaded"));
                page.set_disabled(SOUND_TEST, false);
                page.set_disabled(SOUND_CLEAR, false);
            }
            None => {
                let key = "settings.customSound.notUploaded";
                page.set_attr(SOUND_STATUS, "data-i18n", Some(key));
                page.set_text(SOUND_STATUS, &self.say(key));
                page.set_attr(SOUND_STATUS, "data-status", Some("empty"));
                page.set_disabled(SOUND_TEST, true);
                page.set_disabled(SOUND_CLEAR, true);
            }
        }
    }

    /// The failure of a custom sound, as the status line of the control says it.
    fn show_sound_error(&self, key: &str) {
        self.page.set_attr(SOUND_STATUS, "data-i18n", Some(key));
        self.page.set_text(SOUND_STATUS, &self.say(key));
        self.page
            .set_attr(SOUND_STATUS, "data-status", Some("error"));
    }

    /// The `change` of the file box.
    async fn sound_picked(self: Rc<Self>, file: Option<PickedFile>) {
        let Some(file) = file else {
            self.page.set_value(SOUND_INPUT, "");
            return;
        };
        let control = self.ctx.seams().notify_control;
        match control.save_custom_sound(file).await {
            Ok(SoundSave::Saved) => {
                self.refresh_custom_sound();
                control.play_custom_sound().await;
            }
            Ok(SoundSave::Failed(code)) => {
                let code = if code.is_empty() { "unknown" } else { &code };
                let key = match code {
                    "invalid_mime" => "settings.customSound.errors.invalidMime",
                    "too_large" => "settings.customSound.errors.tooLarge",
                    "read_failed" => "settings.customSound.errors.readFailed",
                    "storage_failed" => "settings.customSound.errors.storageFailed",
                    "decode_failed" => "settings.customSound.errors.decodeFailed",
                    "duration_too_long" => "settings.customSound.errors.durationTooLong",
                    _ => "settings.customSound.errors.generic",
                };
                self.show_sound_error(key);
            }
            Err(_) => self.show_sound_error("settings.customSound.errors.generic"),
        }
        self.page.set_value(SOUND_INPUT, "");
    }

    // --- the editor button

    /// `initOpenConfigFileButton`: ask whether an editor can open the file, and enable the button.
    fn init_open_config_file_button(self: &Rc<Self>) {
        let me = Rc::clone(self);
        self.start(async move { me.open_config_file_info().await });
    }

    async fn open_config_file_info(self: Rc<Self>) {
        if !self.page.has(OPEN_BUTTON) {
            return;
        }
        let unavailable = || self.tl("settings.openConfigInIdeUnavailable", NO_EDITOR_AVAILABLE);
        let response = match self
            .send(HttpRequest::get("/api/system/open-config-file/info"))
            .await
        {
            Ok(response) => response,
            Err(message) => {
                self.page
                    .warn(&format!("open-config-file info fetch failed: {message}"));
                self.disable_open_button(&unavailable());
                return;
            }
        };
        if response.status == 403 {
            let reason = self.tl("settings.openConfigInIdeRemoteBlocked", REMOTE_BLOCKED);
            self.disable_open_button(&reason);
            return;
        }
        if !response.ok() {
            self.disable_open_button(&unavailable());
            return;
        }
        let data = match self.parse(&response.body) {
            Ok(data) => data,
            Err(message) => {
                self.page
                    .warn(&format!("open-config-file info fetch failed: {message}"));
                self.disable_open_button(&unavailable());
                return;
            }
        };
        let falsy = !JsValue::from(&data).is_truthy();
        if falsy || prop(&data, "success") == Some(&Value::Bool(false)) {
            self.disable_open_button(&unavailable());
            return;
        }
        let has_editor = truthy(&data, "editor_available");
        let has_fallback = truthy(&data, "system_fallback_available");
        if !has_editor && !has_fallback {
            let reason = self.tl("settings.openConfigInIdeNoEditor", NO_SUPPORTED_EDITOR);
            self.disable_open_button(&reason);
            return;
        }
        let page = &self.page;
        page.set_disabled(OPEN_BUTTON, false);
        page.set_attr(OPEN_BUTTON, "aria-disabled", None);
        let editor = text_or(&data, "editor", "");
        let verb = if has_editor && truthy(&data, "editor") {
            editor
        } else {
            "system default".to_owned()
        };
        let title = self.tl(
            "settings.openConfigInIdeReady",
            &format!("Open with {verb}"),
        );
        page.set_attr(
            OPEN_BUTTON,
            "title",
            Some(&dialog::replace_first(&title, "{editor}", &verb)),
        );
        if page.has(OPEN_CONFIG_STATUS) {
            page.set_class(OPEN_CONFIG_STATUS, "is-error", false);
            page.set_class(OPEN_CONFIG_STATUS, "is-success", false);
            page.set_text(OPEN_CONFIG_STATUS, "");
        }
    }

    /// `setDisabledWithReason`.
    fn disable_open_button(&self, reason: &str) {
        let page = &self.page;
        page.set_disabled(OPEN_BUTTON, true);
        page.set_attr(OPEN_BUTTON, "aria-disabled", Some("true"));
        page.set_attr(OPEN_BUTTON, "title", Some(reason));
        if page.has(OPEN_CONFIG_STATUS) {
            page.set_text(OPEN_CONFIG_STATUS, reason);
            page.set_class(OPEN_CONFIG_STATUS, "is-error", false);
            page.set_class(OPEN_CONFIG_STATUS, "is-success", false);
        }
    }

    /// `openConfigFileInIde`.
    async fn open_config_file_in_ide(self: Rc<Self>) {
        let page = &self.page;
        if !page.has(OPEN_BUTTON) {
            return;
        }
        let original_disabled = page.is_disabled(OPEN_BUTTON).unwrap_or(false);
        page.set_disabled(OPEN_BUTTON, true);
        let has_status = page.has(OPEN_CONFIG_STATUS);
        if has_status {
            page.set_class(OPEN_CONFIG_STATUS, "is-error", false);
            page.set_class(OPEN_CONFIG_STATUS, "is-success", false);
            page.set_text(
                OPEN_CONFIG_STATUS,
                &self.tl("settings.openConfigInIdeRequesting", OPENING),
            );
        }
        let request = self.json_post("/api/system/open-config-file", "{}".to_owned());
        let failed_text = self.tl("settings.openConfigInIdeFailed", OPEN_FAILED);
        let show_error = |text: &str| {
            if has_status {
                page.set_class(OPEN_CONFIG_STATUS, "is-error", true);
                page.set_text(OPEN_CONFIG_STATUS, text);
            }
        };
        match self.send(request).await {
            Err(message) => {
                page.error(&format!("Open config file failed: {message}"));
                show_error(&failed_text);
            }
            Ok(response) => {
                // `await resp.json().catch(() => ({}))`
                let data = self.parse(&response.body).unwrap_or_else(|_| json!({}));
                if !response.ok() {
                    show_error(&text_or(&data, "error", &failed_text));
                } else if data.is_null() {
                    // `data.success` of null throws, and the catch says that it failed.
                    page.error(
                        "Open config file failed: Cannot read properties of null (reading 'success')",
                    );
                    show_error(&failed_text);
                } else if prop(&data, "success") == Some(&Value::Bool(false)) {
                    show_error(&text_or(&data, "error", &failed_text));
                } else {
                    let path = text_or(&data, "path", "");
                    if page.has(CONFIG_PATH) && !path.is_empty() {
                        page.set_value(CONFIG_PATH, &path);
                        page.set_attr(CONFIG_PATH, "data-i18n-value", None);
                    }
                    if has_status {
                        page.set_class(OPEN_CONFIG_STATUS, "is-success", true);
                        let editor = text_or(&data, "editor", "system");
                        let template = self.tl("settings.openConfigInIdeOpened", OPENED_WITH);
                        page.set_text(
                            OPEN_CONFIG_STATUS,
                            &dialog::replace_first(&template, "{editor}", &editor),
                        );
                    }
                }
            }
        }
        if page.has(OPEN_BUTTON) {
            page.set_disabled(OPEN_BUTTON, original_disabled);
        }
    }

    // --- the address check of the Bark link

    /// `initBarkBaseUrlStatus`: the check is drawn once now, and again when the person asks or the
    /// language changes.
    fn init_bark_base_url_status(self: &Rc<Self>) {
        let page = &self.page;
        if !(page.has(BASE_ITEM) && page.has(BASE_MESSAGE) && page.has(BASE_SUGGESTION)) {
            return;
        }
        self.state.borrow_mut().base_url_ready = true;
        self.render_base_url_status_in_background();
    }

    fn render_base_url_status_in_background(self: &Rc<Self>) {
        let me = Rc::clone(self);
        self.start(async move { me.render_base_url_status().await });
    }

    /// `renderStatus`.
    async fn render_base_url_status(self: Rc<Self>) {
        let page = &self.page;
        let hide = || page.set_hidden(BASE_ITEM, true);
        let response = match self
            .send(HttpRequest::get("/api/system/network-base-url-status"))
            .await
        {
            Ok(response) => response,
            Err(message) => {
                page.warn(&format!("network-base-url-status fetch failed: {message}"));
                hide();
                return;
            }
        };
        if !response.ok() {
            hide();
            return;
        }
        let data = match self.parse(&response.body) {
            Ok(data) => data,
            Err(message) => {
                page.warn(&format!("network-base-url-status fetch failed: {message}"));
                hide();
                return;
            }
        };
        if !JsValue::from(&data).is_truthy() || prop(&data, "success") == Some(&Value::Bool(false))
        {
            hide();
            return;
        }
        let is_loopback = prop(&data, "is_loopback") == Some(&Value::Bool(true));
        let effective = text_or(&data, "effective_base_url", "");
        let has_effective = truthy(&data, "effective_base_url");
        let suggested = text_or(&data, "suggested_lan_base_url", "");
        let has_suggested = truthy(&data, "suggested_lan_base_url");
        let recommendation = match prop(&data, "recommendation") {
            Some(found) if JsValue::from(found).is_truthy() => found.clone(),
            _ => Value::String("ok".to_owned()),
        };
        if recommendation == Value::String("ok".to_owned()) {
            let text = self.tl("settings.baseUrlStatusOk", BASE_OK);
            page.set_text(
                BASE_MESSAGE,
                &dialog::replace_first(&text, "{url}", &effective),
            );
            page.set_text(BASE_SUGGESTION, "");
            page.set_hidden(BASE_ITEM, false);
            page.set_class(BASE_ITEM, "is-warning", false);
            page.set_class(BASE_ITEM, "is-ok", true);
            page.set_hidden(BASE_COPY, true);
            return;
        }
        page.set_hidden(BASE_ITEM, false);
        page.set_class(BASE_ITEM, "is-ok", false);
        page.set_class(BASE_ITEM, "is-warning", true);
        if is_loopback && has_effective {
            let text = self.tl("settings.baseUrlStatusLoopback", BASE_LOOPBACK);
            page.set_text(
                BASE_MESSAGE,
                &dialog::replace_first(&text, "{url}", &effective),
            );
        } else {
            page.set_text(
                BASE_MESSAGE,
                &self.tl("settings.baseUrlStatusUnreachable", BASE_UNREACHABLE),
            );
        }
        if !has_suggested {
            page.set_text(
                BASE_SUGGESTION,
                &self.tl("settings.baseUrlSuggestNoLan", BASE_SUGGEST_NO_LAN),
            );
            page.set_hidden(BASE_COPY, true);
            page.set_attr(BASE_COPY, "data-lan-url", Some(""));
        } else {
            page.set_text(
                BASE_SUGGESTION,
                &self.tl("settings.baseUrlSuggestLan", BASE_SUGGEST_LAN),
            );
            page.set_hidden(BASE_COPY, false);
            page.set_attr(BASE_COPY, "data-lan-url", Some(&suggested));
            page.set_attr(BASE_COPY, "title", Some(&suggested));
        }
    }

    /// The copy button: copy the LAN address, and say so on the button for a moment.
    fn copy_base_url(self: &Rc<Self>) {
        let url = self
            .page
            .attr(BASE_COPY, "data-lan-url")
            .unwrap_or_default();
        if url.is_empty() {
            return;
        }
        // Started inside the click, because Safari lets a clipboard write through only then.
        let copying = self.page.copy_text(&url);
        let me = Rc::clone(self);
        self.start(async move {
            let copied = copying.await;
            let label = if copied {
                me.tl("settings.baseUrlCopied", "Copied")
            } else {
                me.tl("status.copyFailed", "Copy failed")
            };
            if !me.page.set_span_text(BASE_COPY, &label) {
                return;
            }
            let weak = me.me.clone();
            let token = me.ctx.scheduler().after(
                COPY_FEEDBACK_MS,
                Box::new(move || {
                    if let Some(manager) = weak.upgrade() {
                        let text = manager.tl("settings.baseUrlCopyLan", "Copy LAN address");
                        manager.page.set_span_text(BASE_COPY, &text);
                    }
                }),
            );
            // `clearTimeout(feedbackTimer)`: a new token drops the old one, which cancels it.
            me.state.borrow_mut().copy_label = Some(token);
        });
    }

    // --- the listeners

    /// `initEventListeners`.
    fn init_event_listeners(self: &Rc<Self>) {
        if std::mem::replace(&mut self.state.borrow_mut().listeners_wired, true) {
            return;
        }
        let weak = self.me.clone();
        self.page.wire(Rc::new(move |event| match weak.upgrade() {
            Some(manager) => manager.handle(event),
            None => false,
        }));
        // `_wireCustomSoundControls` ends with a `refresh()`.
        self.refresh_custom_sound();
    }

    /// Everything that the page tells the dialog comes here. The answer asks the page to cancel
    /// the default action of a key.
    pub fn handle(self: &Rc<Self>, event: Event) -> bool {
        let me = Rc::clone(self);
        match event {
            Event::Open => self.show_settings(),
            Event::Close | Event::Backdrop => self.hide_settings(),
            Event::TestNotification => self.start(async move { me.test_notification().await }),
            Event::TestBark => self.start(async move { me.test_bark().await }),
            Event::ToggleDeviceKey => self.toggle_device_key(),
            Event::ResetSettings => self.reset_settings(),
            Event::ResetFeedback => self.start(async move { me.reset_feedback_config().await }),
            Event::OpenConfigFile => self.start(async move { me.open_config_file_in_ide().await }),
            Event::RecheckBaseUrl => {
                if self.state.borrow().base_url_ready {
                    self.render_base_url_status_in_background();
                }
            }
            Event::CopyBaseUrl => self.copy_base_url(),
            Event::SoundTest => self.start(async move {
                me.ctx.seams().notify_control.play_custom_sound().await;
            }),
            Event::SoundClear => {
                self.ctx.seams().notify_control.clear_custom_sound();
                self.refresh_custom_sound();
            }
            Event::SoundPicked(file) => self.start(async move { me.sound_picked(file).await }),
            Event::Countdown(text) => self.on_countdown(&text),
            Event::ReplyPrompt(text) => {
                self.queue_feedback_update(FeedbackUpdate::ResubmitPrompt(text))
            }
            Event::ReplySuffix(text) => {
                self.queue_feedback_update(FeedbackUpdate::PromptSuffix(text))
            }
            Event::ReplyMode(text) => self.on_mode(&text),
            Event::AddRow(kind) => self.add_prompt_row(kind),
            Event::Input { id, value } => {
                if id == "sound-volume" {
                    self.page
                        .set_text_of_first(".volume-value", &format!("{value}%"));
                }
            }
            Event::Change { id, checked, value } => self.on_change(&id, checked, &value),
            Event::LangChanged => self.refresh_language_dependent_texts(),
            Event::PermissionChanged => self.update_status(),
            Event::Key(key) => return self.on_key(&key),
            Event::Row { kind, index, event } => self.on_row(kind, index, event),
        }
        false
    }

    /// `_refreshLanguageDependentTexts`: the panels that show a server answer ask again through
    /// the code that painted them, so that a switched page and a freshly loaded one cannot differ.
    fn refresh_language_dependent_texts(self: &Rc<Self>) {
        self.init_open_config_file_button();
        if self.state.borrow().base_url_ready {
            self.render_base_url_status_in_background();
        }
        // The four rows are built by script, but they also carry `data-i18n` for the first paint,
        // and the translation pass has just put the generic text back into them.
        self.update_status();
        // The rows of the two lists were built in the old language.
        for kind in PromptKind::ALL {
            self.sync_prompt_list(kind);
        }
    }

    /// The hook that runs after a language switch: the page holds the new preference, and the
    /// server is told. Only a switch that is still the newest runs it.
    pub fn after_language_switch(self: &Rc<Self>, event: &SwitchEvent) {
        self.page.set_config_lang(&event.value);
        self.queue_language_preference_save(event.value.clone());
    }

    /// `_queueLanguagePreferenceSave`.
    fn queue_language_preference_save(self: &Rc<Self>, language: String) {
        let begin = {
            let mut state = self.state.borrow_mut();
            state.pending_language = Some(language);
            !std::mem::replace(&mut state.language_running, true)
        };
        if begin {
            let me = Rc::clone(self);
            self.start(async move { me.drain_language_queue().await });
        }
    }

    /// `_drainLanguagePreferenceSaveQueue`.
    async fn drain_language_queue(self: Rc<Self>) {
        let mut last = SyncOutcome {
            ok: true,
            persisted: true,
        };
        loop {
            let next = self.state.borrow_mut().pending_language.take();
            let Some(language) = next else { break };
            last = self.post_language_preference(&language).await;
        }
        self.state.borrow_mut().language_running = false;
        // The server took the language but could not write it: the page is in the new language
        // now and will not be after a restart. A request that failed says nothing here.
        if last.ok && !last.persisted {
            self.show_status(&self.say("settings.configNotPersisted"), StatusKind::Error);
        }
    }

    /// `_postLanguagePreference`.
    async fn post_language_preference(&self, language: &str) -> SyncOutcome {
        self.suppress_echo();
        let request = self.json_post(
            "/api/update-language",
            json!({ "language": language }).to_string(),
        );
        match self.send(request).await {
            Err(message) => {
                self.page
                    .warn(&format!("Persist language preference failed: {message}"));
                SyncOutcome::FAILED
            }
            Ok(response) if !response.ok() => {
                self.page.warn(&format!(
                    "Persist language preference failed: {}",
                    response.status
                ));
                SyncOutcome::FAILED
            }
            Ok(response) => {
                // The answer is only read for `persisted`. One that cannot be read is a normal
                // answer, and `persisted: false` is only ever sent as false.
                let persisted = self
                    .parse(&response.body)
                    .ok()
                    .is_none_or(|data| prop(&data, "persisted") != Some(&Value::Bool(false)));
                SyncOutcome {
                    ok: true,
                    persisted,
                }
            }
        }
    }

    // --- the reply settings

    /// `loadFeedbackConfig`.
    async fn load_feedback_config(&self) -> FeedbackConfig {
        let request = HttpRequest::get("/api/get-feedback-prompts").with_no_store();
        match self.send(request).await {
            Ok(response) if response.ok() => match self.parse(&response.body) {
                Ok(body) => {
                    if body.is_null() {
                        // `data.status` of null throws, and the catch warns.
                        self.page
                            .warn(&format!("Load feedback config failed: {}", null_read(true)));
                    }
                    self.show_config_path(&body);
                    load_feedback(true, Some(&body))
                }
                Err(message) => {
                    self.page
                        .warn(&format!("Load feedback config failed: {message}"));
                    FeedbackConfig::default()
                }
            },
            Ok(_) => FeedbackConfig::default(),
            Err(message) => {
                self.page
                    .warn(&format!("Load feedback config failed: {message}"));
                FeedbackConfig::default()
            }
        }
    }

    /// The box of the config file shows `meta.config_file` of the answer. In the old page that is
    /// done by `fetchFeedbackPromptsFresh` (`multi_task.js:818-826`), which reads the same answer.
    /// That function is not ported, and nothing else fills the box (it holds a placeholder until
    /// then), so the dialog does it where it reads the answer.
    fn show_config_path(&self, body: &Value) {
        if prop(body, "status") != Some(&Value::String("success".to_owned()))
            || !truthy(body, "config")
        {
            return;
        }
        let Some(meta) = prop(body, "meta") else {
            return;
        };
        let path = text_or(meta, "config_file", "");
        if path.is_empty() || !self.page.has(CONFIG_PATH) {
            return;
        }
        self.page.set_value(CONFIG_PATH, &path);
        self.page.set_attr(CONFIG_PATH, "data-i18n-value", None);
    }

    /// `updateFeedbackUI`.
    pub fn update_feedback_ui(&self) {
        let config = self.feedback_config();
        self.page.set_value(
            "feedback-countdown",
            &jscompat::number_to_string(config.frontend_countdown),
        );
        self.page
            .set_value("feedback-resubmit-prompt", &config.resubmit_prompt);
        self.page
            .set_value("feedback-prompt-suffix", &config.prompt_suffix);
        self.render_prompt_switching();
    }

    /// `_renderPromptSwitching`: the two lists and the mode, drawn from the copy of the server's
    /// settings. The rows are built here and nowhere else. A row that the person added and left
    /// empty is gone after this, and the server does not keep it either.
    fn render_prompt_switching(&self) {
        let config = self.feedback_config();
        self.page
            .set_value("feedback-resubmit-mode", config.resubmit_mode);
        let followups: Vec<RowValue> = config
            .resubmit_followups
            .iter()
            .map(|text| RowValue::Sentence(text.clone()))
            .collect();
        let presets: Vec<RowValue> = config
            .prompt_suffix_presets
            .iter()
            .map(|preset| RowValue::Preset {
                phase: preset.phase.clone(),
                label: preset.label.clone(),
                suffix: preset.suffix.clone(),
            })
            .collect();
        for (kind, rows) in [
            (PromptKind::Followups, followups),
            (PromptKind::Presets, presets),
        ] {
            if self.page.row_count(kind).is_none() {
                continue;
            }
            self.page.fill_rows(kind, &rows);
            self.sync_prompt_list(kind);
        }
    }

    /// `_syncPromptList`: everything in a list that is a text for the person, and whether a button
    /// can still be used.
    fn sync_prompt_list(&self, kind: PromptKind) {
        let Some(count) = self.page.row_count(kind) else {
            return;
        };
        let view = list_view(kind, count);
        let words = |say: &Say| match say {
            Say::Text(text) => text.clone(),
            Say::Key { key, params } => self.say_args(key, &args_of(params)),
        };
        let rows: Vec<RowSync> = view
            .rows
            .iter()
            .map(|row| RowSync {
                title: words(&row.texts.title),
                up: words(&row.texts.up),
                down: words(&row.texts.down),
                remove: words(&row.texts.remove),
                up_at_edge: row.up_disabled,
                down_at_edge: row.down_disabled,
            })
            .collect();
        let fields = match kind {
            PromptKind::Followups => FieldTexts::Followups {
                placeholder: self.say("settings.followupPlaceholder"),
            },
            PromptKind::Presets => FieldTexts::Presets {
                phase: self.say("settings.presetPhase"),
                label: self.say("settings.presetLabel"),
                suffix: self.say("settings.presetSuffix"),
                phase_placeholder: self.say("settings.presetPhasePlaceholder"),
                label_placeholder: self.say("settings.presetLabelPlaceholder"),
                suffix_placeholder: self.say("settings.presetSuffixPlaceholder"),
            },
        };
        self.page.sync_rows(kind, &rows, &fields);
        let ids = kind.ids();
        self.page.set_text(ids.count, &words(&view.count));
        self.page.set_hidden(ids.empty, view.empty_hidden);
        self.page.set_disabled(ids.add, view.add_disabled);
        self.page.set_text(ids.badge, &view.badge);
        self.page.set_hidden(ids.badge, view.badge_hidden);
    }

    /// `_savePromptList`: queue the rows as the boxes hold them. A list that is not in the page
    /// reads nothing, which is not the same as no rows: that would empty the server's list.
    fn save_prompt_list(self: &Rc<Self>, kind: PromptKind) {
        let Some(boxes) = self.page.row_boxes(kind) else {
            return;
        };
        let text = |row: &Vec<String>, at: usize| row.get(at).map_or("", String::as_str).to_owned();
        let update = match kind {
            PromptKind::Followups => {
                let sentences: Vec<String> = boxes.iter().map(|row| text(row, 0)).collect();
                FeedbackUpdate::Followups(followups_from_boxes(
                    sentences.iter().map(String::as_str),
                ))
            }
            PromptKind::Presets => {
                let lines: Vec<[String; 3]> = boxes
                    .iter()
                    .map(|row| [text(row, 0), text(row, 1), text(row, 2)])
                    .collect();
                FeedbackUpdate::Presets(presets_from_boxes(
                    lines
                        .iter()
                        .map(|line| [line[0].as_str(), line[1].as_str(), line[2].as_str()]),
                ))
            }
        };
        self.queue_feedback_update(update);
    }

    /// `_addPromptRow`: a new row is empty and changes nothing that is saved. The person is put
    /// in its first box.
    fn add_prompt_row(&self, kind: PromptKind) {
        let Some(count) = self.page.row_count(kind) else {
            return;
        };
        if !kind.can_add(count) {
            return;
        }
        let row = match kind {
            PromptKind::Followups => RowValue::Sentence(String::new()),
            PromptKind::Presets => RowValue::Preset {
                phase: String::new(),
                label: String::new(),
                suffix: String::new(),
            },
        };
        self.page.append_row(kind, &row);
        self.sync_prompt_list(kind);
        self.page.focus_prompt(kind, Focus::FirstBox(count));
    }

    /// What happened in a row of a list.
    fn on_row(self: &Rc<Self>, kind: PromptKind, index: usize, event: RowEvent) {
        match event {
            RowEvent::Input => self.save_prompt_list(kind),
            RowEvent::Leave { field, text } => {
                let max = if field == BoxField::Phase {
                    PRESET_PHASE_MAX
                } else {
                    PRESET_LABEL_MAX
                };
                // The box shows what the server keeps: the spaces at both ends go when it is left.
                if let Some(kept) = leave_condition_box(&text, max) {
                    self.page.set_row_box(kind, index, field, &kept);
                }
                self.save_prompt_list(kind);
            }
            RowEvent::Press(action) => self.act_on_row(kind, index, action),
        }
    }

    /// `_actOnPromptRow`.
    fn act_on_row(
        self: &Rc<Self>,
        kind: PromptKind,
        index: usize,
        action: aiia_ui_core::settings_rules::RowAction,
    ) {
        let Some(rows) = self.page.row_count(kind) else {
            return;
        };
        let Some(acted) = aiia_ui_core::settings_rules::act(rows, index, action) else {
            return;
        };
        match acted.order {
            Order::Remove { index } => self.page.remove_row(kind, index),
            Order::Move { from, to } => self.page.move_row(kind, from, to),
        }
        self.sync_prompt_list(kind);
        self.save_prompt_list(kind);
        self.page.focus_prompt(kind, acted.focus);
    }

    /// The countdown box was left.
    fn on_countdown(self: &Rc<Self>, text: &str) {
        let kept = self.state.borrow().feedback.frontend_countdown;
        match countdown_box(text, Some(kept)) {
            CountdownBox::Restore { shown } => self.page.set_value("feedback-countdown", &shown),
            CountdownBox::Save { value, rewrite } => {
                // The box shows what the server keeps, not what was typed.
                if let Some(shown) = rewrite {
                    self.page.set_value("feedback-countdown", &shown);
                }
                self.queue_feedback_update(FeedbackUpdate::Countdown(value));
            }
        }
    }

    /// The mode box changed.
    fn on_mode(self: &Rc<Self>, text: &str) {
        let shown = mode_box(text);
        if shown.rewrite {
            self.page.set_value("feedback-resubmit-mode", shown.value);
        }
        self.queue_feedback_update(FeedbackUpdate::Mode(shown.value));
    }

    /// `_queueFeedbackConfigSaveFromUi`: keep typing for a moment before saving, and send what
    /// piled up as one request.
    fn queue_feedback_update(self: &Rc<Self>, update: FeedbackUpdate) {
        let (key, value) = update.entry();
        let weak = self.me.clone();
        let token = self.ctx.scheduler().after(
            FEEDBACK_DEBOUNCE_MS,
            Box::new(move || {
                let Some(manager) = weak.upgrade() else {
                    return;
                };
                // The token of this timer stays where it is. A guard must not drop from inside
                // its own callback, and the next edit or reset replaces it.
                let merged = manager.state.borrow_mut().pending_debounced.take();
                manager.save_feedback_config(merged.unwrap_or_default());
            }),
        );
        let mut state = self.state.borrow_mut();
        state.feedback_edit_epoch += 1;
        state
            .pending_debounced
            .get_or_insert_with(Map::new)
            .insert(key.to_owned(), value);
        // `clearTimeout`: the new token replaces the old one, whose drop cancels it.
        state.debounce = Some(token);
    }

    /// `_cancelPendingFeedbackConfigUiSave`.
    fn cancel_pending_feedback_ui_save(&self) {
        let mut state = self.state.borrow_mut();
        state.debounce = None;
        state.pending_debounced = None;
    }

    /// `saveFeedbackConfig`: keep the newest values and make sure that one run is saving.
    pub fn save_feedback_config(self: &Rc<Self>, updates: Map<String, Value>) {
        let begin = {
            let mut state = self.state.borrow_mut();
            let pending = state.pending_feedback.get_or_insert_with(Map::new);
            for (key, value) in updates {
                pending.insert(key, value);
            }
            state.feedback_flight.is_none()
        };
        if begin {
            let me = Rc::clone(self);
            let flight = async move { me.drain_feedback_queue().await }
                .boxed_local()
                .shared();
            self.state.borrow_mut().feedback_flight = Some(flight.clone());
            self.start(flight);
        }
    }

    /// `_drainFeedbackConfigSaveQueue`.
    async fn drain_feedback_queue(self: Rc<Self>) {
        self.run_feedback_queue().await;
        self.state.borrow_mut().feedback_flight = None;
    }

    async fn run_feedback_queue(&self) {
        let save_epoch = self.state.borrow().feedback_save_epoch;
        let mut acknowledged = Map::new();
        let mut final_result: Option<FeedbackSave> = None;
        loop {
            let next = self.state.borrow_mut().pending_feedback.take();
            let Some(updates) = next else { break };
            let result = self.post_feedback_updates(&updates).await;
            final_result = Some(result.clone());
            if save_epoch != self.state.borrow().feedback_save_epoch {
                return;
            }
            match &result {
                FeedbackSave::Saved { .. } => {
                    for (key, value) in updates {
                        acknowledged.insert(key, value);
                    }
                }
                FeedbackSave::Refused(_) if self.state.borrow().pending_feedback.is_none() => {
                    self.keep_acknowledged(&acknowledged);
                    self.notice(&feedback_save_notice(&result));
                    return;
                }
                FeedbackSave::Refused(_) => {}
            }
        }
        if save_epoch != self.state.borrow().feedback_save_epoch {
            return;
        }
        self.keep_acknowledged(&acknowledged);
        if let Some(result) = final_result {
            self.notice(&feedback_save_notice(&result));
        }
    }

    /// Take the values that the server acknowledged into the copy of its settings.
    fn keep_acknowledged(&self, acknowledged: &Map<String, Value>) {
        if !acknowledged.is_empty() {
            self.state.borrow_mut().feedback.merge(acknowledged);
        }
    }

    /// `_postFeedbackConfigUpdates`.
    async fn post_feedback_updates(&self, updates: &Map<String, Value>) -> FeedbackSave {
        self.suppress_echo();
        let request = self.json_post(
            "/api/update-feedback-config",
            Value::Object(updates.clone()).to_string(),
        );
        match self.send(request).await {
            Err(message) => {
                self.page
                    .error(&format!("Save feedback config failed: {message}"));
                feedback_save_outcome(false, Some(&Value::Null))
            }
            Ok(response) => {
                let body = self.parse(&response.body).ok();
                if body.as_ref().is_some_and(Value::is_null) {
                    // `data.status` of null throws, and the catch logs it.
                    self.page.error(&format!(
                        "Save feedback config failed: {}",
                        null_read(response.ok())
                    ));
                }
                feedback_save_outcome(response.ok(), body.as_ref())
            }
        }
    }

    /// `_flushStaleFeedbackConfigSaveBeforeReset`: a save that is waiting or on its way is
    /// overtaken by the reset, so it must not write its values back afterwards.
    async fn flush_stale_feedback_save_before_reset(&self) {
        self.cancel_pending_feedback_ui_save();
        let flight = {
            let mut state = self.state.borrow_mut();
            state.pending_feedback = None;
            state.feedback_save_epoch += 1;
            state.feedback_edit_epoch += 1;
            state.feedback_flight.clone()
        };
        if let Some(flight) = flight {
            flight.await;
        }
    }

    /// `resetFeedbackConfig`.
    async fn reset_feedback_config(self: Rc<Self>) {
        let message = self.tl("settings.resetFeedbackConfirm", RESET_FEEDBACK_CONFIRM);
        if !self.page.confirm(&message) {
            return;
        }
        self.flush_stale_feedback_save_before_reset().await;
        self.suppress_echo();
        let request = HttpRequest::post("/api/reset-feedback-config")
            .with_header("Content-Type", "application/json");
        let response = match self.send(request).await {
            Ok(response) => response,
            Err(message) => {
                self.page
                    .error(&format!("Reset feedback config failed: {message}"));
                self.show_status(
                    &self.say("settings.feedbackConfigResetFailed"),
                    StatusKind::Error,
                );
                return;
            }
        };
        let body = self.parse(&response.body).ok();
        if body.as_ref().is_some_and(Value::is_null) {
            // `data.status` of null throws, and the catch logs it. A refusal reads `data.message`
            // of null instead, and that throws too. The line on screen is the plain failure.
            self.page.error(&format!(
                "Reset feedback config failed: {}",
                null_read(response.ok())
            ));
        }
        let outcome = feedback_reset_outcome(response.ok(), body.as_ref());
        if let FeedbackReset::Done { defaults, .. } = &outcome {
            match defaults {
                ResetDefaults::Keys(keys) => self.state.borrow_mut().feedback.merge(keys),
                ResetDefaults::Nothing => {}
                ResetDefaults::Reload => {
                    let config = self.load_feedback_config().await;
                    self.state.borrow_mut().feedback = config;
                }
            }
        } else {
            self.notice(&outcome.notice());
            return;
        }
        self.update_feedback_ui();
        self.notice(&outcome.notice());
    }
}
