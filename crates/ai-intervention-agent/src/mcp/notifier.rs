//! The hook through which a new task reaches the notification channels, and the notifier that
//! sends through the notification manager.
//!
//! `server_feedback.py` does this in `_dispatch_new_task_notification`, `_retract_bark_push` and
//! `_wait_for_bark_retractions`. The tool calls [`NewTaskNotifier`]. [`ManagerNotifier`] is the
//! real one, on a [`NotificationManager`]. [`NoNotifier`] stays for tests that need no channel.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures_util::FutureExt;
use serde_json::{Map, Value};
use tokio::runtime::Handle;

use super::settings::WebUiSettings;
use crate::clock::Clock;
use crate::config::ConfigHandle;
use crate::i18n;
use crate::notify::bark_options::{BARK_FULL_MESSAGE_KEY, BARK_FULL_MESSAGE_MAX};
use crate::notify::manager::{NotificationManager, NotificationRequest};
use crate::notify::models::{NotificationPriority, NotificationTrigger, NotificationType};
use crate::notify::settings::SettingsHandle;
use crate::web::system_host::base_url::{OwnAddress, Sections, resolve_external_base_url};
use crate::web::system_host::config_view;

/// The logger of `server_feedback.py`, which holds the Python code that this file ports.
const LOGGER: &str = "ai_intervention_agent.server_feedback";

/// How many characters of the prompt the push shows. The rest is cut and marked with `...`.
pub const PREVIEW_CHARS: usize = 100;

/// The `source` that the push metadata names for a task of the MCP tool.
pub const TASK_SOURCE: &str = "interactive_feedback";

/// The locale key of the push title.
const TITLE_KEY: &str = "notify.newRequestTitle";

/// How long `shutdown` lets the sends that run finish. Python's `atexit` hook waits this long: it
/// is about one Bark request, and short enough that nobody notices a slow exit.
pub const EXIT_GRACE: Duration = Duration::from_millis(1500);

/// A task that was just created in the Web UI.
#[derive(Debug, Clone, Copy)]
pub struct NewTask<'a> {
    pub task_id: &'a str,
    /// The whole prompt, before any cut for the push text.
    pub message: &'a str,
    /// The Web UI settings of this call: language of the title, address for the link.
    pub web_ui: &'a WebUiSettings,
}

/// Sends the notifications of the tool and takes them back.
///
/// The methods may block, and they block on the notification runtime. The tool calls `new_task`,
/// `wait_for_retractions` and `retract` with a timeout on a thread that may block
/// (`spawn_blocking`). It calls `retract` without a timeout from async code, where it must return
/// at once.
pub trait NewTaskNotifier: Send + Sync {
    /// A task was created. Must not fail the call: a provider that cannot send logs the reason.
    fn new_task(&self, task: &NewTask<'_>);

    /// The task ended (answered, timed out, cancelled or at exit). Take back a push that is still
    /// on a phone. A `timeout` makes the call wait for the provider, as the exit path does.
    fn retract(&self, task_id: &str, timeout: Option<Duration>);

    /// Wait up to `timeout` for the retractions that run in the background. True when all ended.
    fn wait_for_retractions(&self, timeout: Duration) -> bool;
}

/// A notifier that sends nothing.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoNotifier;

impl NewTaskNotifier for NoNotifier {
    fn new_task(&self, _task: &NewTask<'_>) {}

    fn retract(&self, _task_id: &str, _timeout: Option<Duration>) {}

    fn wait_for_retractions(&self, _timeout: Duration) -> bool {
        true
    }
}

/// `_new_request_title`: the push title, in the language of `web_ui.language`. `auto` follows
/// the display language of this system, and English stands in when that cannot be told.
pub fn new_request_title(language: &str) -> String {
    new_request_title_with(language, i18n::detect_system_lang)
}

/// [`new_request_title`] with the system language given by `system`, which runs only for `auto`.
pub fn new_request_title_with(
    language: &str,
    system: impl FnOnce() -> Option<&'static str>,
) -> String {
    let lang = i18n::resolve_lang_with(Some(language), system);
    i18n::get_locale_message(TITLE_KEY, lang, &[])
}

/// The prompt as the push shows it: its first [`PREVIEW_CHARS`] characters, and `...` when there
/// are more. Python slices a `str`, so the cut counts characters and never splits one.
pub fn message_preview(message: &str) -> String {
    let mut preview: String = message.chars().take(PREVIEW_CHARS).collect();
    if message.chars().nth(PREVIEW_CHARS).is_some() {
        preview.push_str("...");
    }
    preview
}

/// The metadata of the push of a task: `task_id` and `source`, then the full prompt when
/// `bark_markdown` is on (cut at `BARK_FULL_MESSAGE_MAX` characters), then `base_url` when there
/// is one. The prompt goes in only for markdown, so that the in-flight file does not hold a second
/// copy of it.
pub fn task_metadata(
    task_id: &str,
    message: &str,
    bark_markdown: bool,
    base_url: &str,
) -> Map<String, Value> {
    let mut metadata = Map::new();
    metadata.insert("task_id".to_owned(), Value::from(task_id));
    metadata.insert("source".to_owned(), Value::from(TASK_SOURCE));
    if bark_markdown {
        let full: String = message.chars().take(BARK_FULL_MESSAGE_MAX).collect();
        metadata.insert(BARK_FULL_MESSAGE_KEY.to_owned(), Value::from(full));
    }
    if !base_url.is_empty() {
        metadata.insert("base_url".to_owned(), Value::from(base_url));
    }
    metadata
}

/// `resolve_external_base_url(web_ui_config, for_external_use=True)`: the address that a phone
/// can open to reach the Web UI. Empty when the address is the loopback one, so that the push
/// has no link and the Bark channel logs that no link was available.
pub fn external_base_url(web_ui: &WebUiSettings, sections: &Sections<'_>) -> String {
    resolve_external_base_url(
        Some(&OwnAddress {
            host: &web_ui.host,
            port: web_ui.port,
            external_base_url: &web_ui.external_base_url,
        }),
        sections,
        true,
    )
}

/// What `_dispatch_new_task_notification` hands to `send_notification`: an immediate send on the
/// system, sound and Bark channels. A channel that has no provider is dropped and not counted
/// as failed. The tool sends this from a thread, because an immediate send waits for the channels.
pub fn new_task_request(
    task: &NewTask<'_>,
    bark_markdown: bool,
    base_url: &str,
    system_language: impl FnOnce() -> Option<&'static str>,
) -> NotificationRequest {
    NotificationRequest {
        title: new_request_title_with(&task.web_ui.language, system_language),
        message: message_preview(task.message),
        trigger: NotificationTrigger::Immediate,
        types: Some(vec![
            NotificationType::System,
            NotificationType::Sound,
            NotificationType::Bark,
        ]),
        metadata: task_metadata(task.task_id, task.message, bark_markdown, base_url),
        priority: NotificationPriority::Normal,
        skip_unavailable: true,
    }
}

/// The directory of the in-flight file: where the config file is. A file name with no directory
/// part means the working directory, as `Path("config.toml").parent` does in Python.
fn inflight_dir(config: &ConfigHandle) -> Option<PathBuf> {
    config.path().map(|file| match file.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir.to_path_buf(),
        _ => PathBuf::from("."),
    })
}

/// The notifier of the MCP process: the notification manager and the way to reach it from code
/// that does not run on the runtime.
///
/// Python has one module-level manager per process. The application owns this one.
pub struct ManagerNotifier {
    manager: NotificationManager,
    config: Arc<ConfigHandle>,
    runtime: Handle,
}

impl ManagerNotifier {
    /// A notifier on `manager`. `config` is where the settings come from at each new task, and
    /// `runtime` is the one that the blocking methods wait on.
    pub fn new(manager: NotificationManager, config: Arc<ConfigHandle>, runtime: Handle) -> Self {
        Self {
            manager,
            config,
            runtime,
        }
    }

    /// The notifier of a process: a manager on the notification settings of `config`, with the
    /// in-flight file beside the config file. Only the Bark channel exists until
    /// [`register_channels`](Self::register_channels) runs, as in Python.
    pub fn for_process(config: &Arc<ConfigHandle>, clock: Arc<dyn Clock>, runtime: Handle) -> Self {
        let dir = inflight_dir(config);
        let manager = NotificationManager::new(
            SettingsHandle::new(config.snapshot().notification.clone()),
            clock,
            dir.as_deref(),
        );
        Self::new(manager, Arc::clone(config), runtime)
    }

    /// The manager, for a caller that adds a channel or reads the status.
    pub fn manager(&self) -> &NotificationManager {
        &self.manager
    }

    /// `initialize_notification_system`: make the channels that the settings turn on, and the
    /// desktop channel where the system has one, and register them. A channel that was there is
    /// closed and replaced, the Bark channel included, so its ledger starts empty.
    pub fn register_channels(&self) {
        self.manager.initialize_notification_system();
    }

    /// The exit of the process: stop the manager, and give the sends that run [`EXIT_GRACE`] to
    /// end. Call it after the exit path took back the pushes, because it closes the channels.
    pub async fn shutdown(&self) {
        self.manager.shutdown(false, EXIT_GRACE).await;
    }

    /// Give the withdrawal to the Bark channel and return. It cannot wait: the tool calls this
    /// from async code, on the path of a cancelled call.
    ///
    /// The manager registers the withdrawal before it returns and has no `await` before that, so
    /// one poll is enough, and a `wait_for_retractions` that follows sees it. Should that change,
    /// the rest of the work moves to the runtime, so that it is not lost.
    fn retract_in_background(&self, task_id: &str) {
        let _entered = self.runtime.enter();
        let manager = self.manager.clone();
        let task_id = task_id.to_owned();
        let mut work = Box::pin(async move { manager.retract_task(&task_id, None).await });
        if work.as_mut().now_or_never().is_none() {
            self.runtime.spawn(work);
        }
    }
}

impl NewTaskNotifier for ManagerNotifier {
    fn new_task(&self, task: &NewTask<'_>) {
        // The settings follow the config file, so a change in the file is in force for this send.
        let settings = self
            .manager
            .apply_config(self.config.snapshot().notification.clone());
        let base_url = {
            let web_ui = config_view::section(&self.config, "web_ui");
            let mdns = config_view::section(&self.config, "mdns");
            let network_security = config_view::section(&self.config, "network_security");
            external_base_url(
                task.web_ui,
                &Sections {
                    web_ui: &web_ui,
                    mdns: &mdns,
                    network_security: &network_security,
                },
            )
        };
        let request = new_task_request(
            task,
            settings.bark_markdown,
            &base_url,
            i18n::detect_system_lang,
        );
        let event_id = self
            .runtime
            .block_on(self.manager.send_notification(request));
        if event_id.is_empty() {
            tracing::debug!(
                target: LOGGER,
                "任务 {} 通知已跳过（通知系统已禁用或没有可用渠道）",
                task.task_id
            );
        } else {
            tracing::debug!(
                target: LOGGER,
                "已为任务 {} 发送通知，事件 ID: {event_id}",
                task.task_id
            );
        }
    }

    fn retract(&self, task_id: &str, timeout: Option<Duration>) {
        match timeout {
            None => self.retract_in_background(task_id),
            Some(_) => self
                .runtime
                .block_on(self.manager.retract_task(task_id, timeout)),
        }
    }

    fn wait_for_retractions(&self, timeout: Duration) -> bool {
        self.runtime
            .block_on(self.manager.wait_for_retractions(timeout))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Mutex, PoisonError};

    use futures_util::future::BoxFuture;
    use serde_json::json;

    use super::*;
    use crate::clock::SystemClock;
    use crate::config::{Config, NotificationConfig};
    use crate::notify::models::NotificationEvent;
    use crate::notify::providers::{Delivery, NotificationProvider, ProviderError};

    /// A channel that writes down what it is asked to do.
    struct Spy {
        kind: NotificationType,
        events: Mutex<Vec<NotificationEvent>>,
        background: Mutex<Vec<String>>,
        inline: Mutex<Vec<(String, Option<Duration>)>>,
        waits: Mutex<Vec<Duration>>,
        all_ended: bool,
    }

    impl Spy {
        fn new(kind: NotificationType) -> Arc<Self> {
            Self::build(kind, true)
        }

        /// A channel whose background withdrawals never end.
        fn never_ended(kind: NotificationType) -> Arc<Self> {
            Self::build(kind, false)
        }

        fn build(kind: NotificationType, all_ended: bool) -> Arc<Self> {
            Arc::new(Self {
                kind,
                events: Mutex::new(Vec::new()),
                background: Mutex::new(Vec::new()),
                inline: Mutex::new(Vec::new()),
                waits: Mutex::new(Vec::new()),
                all_ended,
            })
        }

        fn events(&self) -> Vec<NotificationEvent> {
            self.events
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        }

        fn background(&self) -> Vec<String> {
            self.background
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        }
    }

    impl NotificationProvider for Spy {
        fn notification_type(&self) -> NotificationType {
            self.kind
        }

        fn send<'a>(
            &'a self,
            event: &'a NotificationEvent,
        ) -> BoxFuture<'a, Result<Delivery, ProviderError>> {
            self.events
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(event.clone());
            Box::pin(std::future::ready(Ok(Delivery::sent())))
        }

        fn retract_in_background(&self, task_id: &str) -> Result<(), ProviderError> {
            self.background
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(task_id.to_owned());
            Ok(())
        }

        fn retract<'a>(
            &'a self,
            task_id: &'a str,
            timeout: Option<Duration>,
        ) -> BoxFuture<'a, bool> {
            self.inline
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push((task_id.to_owned(), timeout));
            Box::pin(std::future::ready(true))
        }

        fn wait_for_retractions(&self, timeout: Duration) -> BoxFuture<'_, bool> {
            self.waits
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(timeout);
            Box::pin(std::future::ready(self.all_ended))
        }
    }

    struct Rig {
        notifier: Arc<ManagerNotifier>,
        config: Arc<ConfigHandle>,
    }

    /// A notifier on a manager that has the given channels and the given notification settings.
    /// Call it inside a runtime: the notifier keeps the handle of the current one.
    fn rig(channels: &[&Arc<Spy>], edit: impl FnOnce(&mut NotificationConfig)) -> Rig {
        let mut config = Config::default();
        edit(&mut config.notification);
        let config = Arc::new(ConfigHandle::new(config));
        let manager = NotificationManager::new(
            SettingsHandle::new(config.snapshot().notification.clone()),
            Arc::new(SystemClock::new()),
            None,
        );
        for spy in channels {
            manager.register_provider(spy.kind, Arc::clone(*spy) as Arc<dyn NotificationProvider>);
        }
        let notifier = Arc::new(ManagerNotifier::new(
            manager,
            Arc::clone(&config),
            Handle::current(),
        ));
        Rig { notifier, config }
    }

    /// `new_task` as the tool runs it: on a thread that may block.
    async fn new_task(
        notifier: &Arc<ManagerNotifier>,
        task_id: &str,
        message: &str,
        language: &str,
    ) {
        let notifier = Arc::clone(notifier);
        let (task_id, message) = (task_id.to_owned(), message.to_owned());
        let settings = web_ui(language);
        tokio::task::spawn_blocking(move || {
            notifier.new_task(&NewTask {
                task_id: &task_id,
                message: &message,
                web_ui: &settings,
            });
        })
        .await
        .expect("the thread ends");
    }

    fn web_ui(language: &str) -> WebUiSettings {
        WebUiSettings {
            host: "127.0.0.1".to_owned(),
            port: 8080,
            language: language.to_owned(),
            timeout: 30,
            max_retries: 3,
            retry_delay: 1.0,
            external_base_url: String::new(),
            mdns_hostname: "ai.local".to_owned(),
            trusted_hosts: Vec::new(),
            replace_older_web_ui: true,
        }
    }

    fn none() -> Option<&'static str> {
        None
    }

    #[test]
    fn the_title_follows_the_language_of_the_setting() {
        assert_eq!(
            new_request_title_with("en", none),
            "New question from your AI"
        );
        assert_ne!(
            new_request_title_with("zh-CN", none),
            new_request_title_with("en", none)
        );
        assert_ne!(
            new_request_title_with("zh-TW", none),
            new_request_title_with("zh-CN", none)
        );
    }

    #[test]
    fn auto_takes_the_system_language_and_english_when_there_is_none() {
        assert_eq!(
            new_request_title_with("auto", || Some("zh-CN")),
            new_request_title_with("zh-CN", none)
        );
        assert_eq!(
            new_request_title_with("auto", none),
            new_request_title_with("en", none)
        );
        assert_eq!(
            new_request_title_with("", || Some("zh-TW")),
            new_request_title_with("zh-TW", none)
        );
    }

    #[test]
    fn an_explicit_language_never_asks_the_system() {
        let title = new_request_title_with("en", || panic!("the system language is not needed"));
        assert_eq!(title, "New question from your AI");
    }

    #[test]
    fn a_short_prompt_is_the_message_as_it_is() {
        assert_eq!(message_preview(""), "");
        assert_eq!(message_preview("Ship it?"), "Ship it?");
        let exactly: String = "a".repeat(PREVIEW_CHARS);
        assert_eq!(message_preview(&exactly), exactly);
    }

    #[test]
    fn a_long_prompt_is_cut_at_a_hundred_characters_and_marked() {
        let long: String = "a".repeat(PREVIEW_CHARS + 1);
        assert_eq!(
            message_preview(&long),
            format!("{}...", "a".repeat(PREVIEW_CHARS))
        );
    }

    #[test]
    fn the_cut_counts_characters_and_not_bytes() {
        let wide: String = "é".repeat(PREVIEW_CHARS);
        assert_eq!(message_preview(&wide), wide);
        let emoji: String = "🙂".repeat(PREVIEW_CHARS + 1);
        assert_eq!(
            message_preview(&emoji),
            format!("{}...", "🙂".repeat(PREVIEW_CHARS))
        );
    }

    #[test]
    fn the_metadata_names_the_task_and_its_source() {
        let metadata = task_metadata("t-1", "Ship it?", false, "");
        assert_eq!(
            Value::Object(metadata.clone()),
            json!({"task_id": "t-1", "source": "interactive_feedback"})
        );
        let keys: Vec<&str> = metadata.keys().map(String::as_str).collect();
        assert_eq!(keys, ["task_id", "source"]);
    }

    #[test]
    fn markdown_adds_the_full_prompt_and_the_address_comes_last() {
        let metadata = task_metadata("t-1", "Ship it?", true, "https://aiia.example.com");
        let keys: Vec<&str> = metadata.keys().map(String::as_str).collect();
        assert_eq!(keys, ["task_id", "source", "full_message", "base_url"]);
        assert_eq!(metadata["full_message"], "Ship it?");
        assert_eq!(metadata["base_url"], "https://aiia.example.com");
    }

    #[test]
    fn the_full_prompt_is_cut_at_the_limit_in_characters() {
        let long: String = "字".repeat(BARK_FULL_MESSAGE_MAX + 5);
        let metadata = task_metadata("t-1", &long, true, "");
        assert_eq!(
            metadata["full_message"],
            "字".repeat(BARK_FULL_MESSAGE_MAX).as_str()
        );
    }

    #[test]
    fn the_request_is_an_immediate_send_on_three_channels_that_skips_the_missing_ones() {
        let settings = web_ui("en");
        let task = NewTask {
            task_id: "t-1",
            message: "Ship it?",
            web_ui: &settings,
        };
        let request = new_task_request(&task, false, "", none);
        assert_eq!(request.title, "New question from your AI");
        assert_eq!(request.message, "Ship it?");
        assert_eq!(request.trigger, NotificationTrigger::Immediate);
        assert_eq!(
            request.types,
            Some(vec![
                NotificationType::System,
                NotificationType::Sound,
                NotificationType::Bark
            ])
        );
        assert_eq!(request.priority, NotificationPriority::Normal);
        assert!(request.skip_unavailable);
    }

    #[test]
    fn a_loopback_address_gives_no_base_url_and_an_explicit_one_wins() {
        let empty = Map::new();
        let sections = Sections {
            web_ui: &empty,
            mdns: &empty,
            network_security: &empty,
        };
        assert_eq!(external_base_url(&web_ui("en"), &sections), "");

        let mut settings = web_ui("en");
        settings.external_base_url = " https://aiia.example.com// ".to_owned();
        assert_eq!(
            external_base_url(&settings, &sections),
            "https://aiia.example.com"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_new_task_sends_one_event_with_the_request_of_the_task() {
        let bark = Spy::new(NotificationType::Bark);
        let rig = rig(&[&bark], |_| {});
        new_task(&rig.notifier, "t-1", "Ship it?", "en").await;

        let events = bark.events();
        assert_eq!(events.len(), 1);
        let event = &events[0];
        assert_eq!(event.title, "New question from your AI");
        assert_eq!(event.message, "Ship it?");
        assert_eq!(event.trigger, NotificationTrigger::Immediate);
        assert_eq!(event.types, [NotificationType::Bark]);
        assert_eq!(
            Value::Object(event.metadata.clone()),
            json!({"task_id": "t-1", "source": "interactive_feedback"})
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_desktop_channel_is_used_only_when_the_settings_turn_it_on() {
        let system = Spy::new(NotificationType::System);
        let sound = Spy::new(NotificationType::Sound);
        let off = rig(&[&system, &sound], |_| {});
        new_task(&off.notifier, "t-1", "Ship it?", "en").await;
        assert!(system.events().is_empty());
        assert_eq!(sound.events().len(), 1);

        let on = rig(&[&system, &sound], |notification| {
            notification.system_enabled = true;
        });
        new_task(&on.notifier, "t-2", "Ship it?", "en").await;
        assert_eq!(system.events().len(), 1);
        assert_eq!(
            system.events()[0].types,
            [NotificationType::System, NotificationType::Sound]
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_task_with_no_channel_to_send_on_sends_nothing() {
        let rig = rig(&[], |_| {});
        new_task(&rig.notifier, "t-1", "Ship it?", "en").await;
        assert_eq!(
            rig.notifier.manager().get_status()["stats"]["events_total"],
            0
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn notifications_that_are_off_send_nothing() {
        let bark = Spy::new(NotificationType::Bark);
        let rig = rig(&[&bark], |notification| notification.enabled = false);
        new_task(&rig.notifier, "t-1", "Ship it?", "en").await;
        assert!(bark.events().is_empty());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn each_new_task_reads_the_settings_from_the_config_again() {
        let bark = Spy::new(NotificationType::Bark);
        let rig = rig(&[&bark], |_| {});
        new_task(&rig.notifier, "t-1", "Ship it?", "en").await;

        let mut changed = (*rig.config.snapshot()).clone();
        changed.notification.bark_markdown = true;
        rig.config.replace(changed);
        new_task(&rig.notifier, "t-2", "Ship it?", "en").await;

        let events = bark.events();
        assert!(!events[0].metadata.contains_key("full_message"));
        assert_eq!(events[1].metadata["full_message"], "Ship it?");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_title_in_the_language_of_the_call() {
        let bark = Spy::new(NotificationType::Bark);
        let rig = rig(&[&bark], |_| {});
        new_task(&rig.notifier, "t-1", "x", "zh-CN").await;
        assert_eq!(
            bark.events()[0].title,
            new_request_title_with("zh-CN", none)
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_withdrawal_without_a_timeout_returns_in_async_code_and_is_already_registered() {
        let bark = Spy::new(NotificationType::Bark);
        let rig = rig(&[&bark], |_| {});
        // No `spawn_blocking`: this is the path of a cancelled call, on a worker of the runtime.
        rig.notifier.retract("t-1", None);
        assert_eq!(bark.background(), ["t-1"]);
        assert!(
            bark.inline
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .is_empty()
        );
    }

    #[test]
    fn a_withdrawal_without_a_timeout_works_on_a_thread_outside_the_runtime() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("runtime");
        let bark = Spy::new(NotificationType::Bark);
        let notifier = runtime.block_on(async { rig(&[&bark], |_| {}).notifier });
        notifier.retract("t-1", None);
        assert_eq!(bark.background(), ["t-1"]);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_withdrawal_with_a_timeout_waits_for_the_channel() {
        let bark = Spy::new(NotificationType::Bark);
        let rig = rig(&[&bark], |_| {});
        let notifier = Arc::clone(&rig.notifier);
        tokio::task::spawn_blocking(move || notifier.retract("t-1", Some(Duration::from_secs(1))))
            .await
            .expect("the thread ends");
        assert_eq!(
            *bark.inline.lock().unwrap_or_else(PoisonError::into_inner),
            [("t-1".to_owned(), Some(Duration::from_secs(1)))]
        );
        assert!(bark.background().is_empty());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_wait_passes_the_budget_on_and_reports_what_the_channel_says() {
        let done = Spy::new(NotificationType::Bark);
        let rig_done = rig(&[&done], |_| {});
        let notifier = Arc::clone(&rig_done.notifier);
        let ended = tokio::task::spawn_blocking(move || {
            notifier.wait_for_retractions(Duration::from_millis(1500))
        })
        .await
        .expect("the thread ends");
        assert!(ended);
        assert_eq!(
            *done.waits.lock().unwrap_or_else(PoisonError::into_inner),
            [Duration::from_millis(1500)]
        );

        let stuck = Spy::never_ended(NotificationType::Bark);
        let rig_stuck = rig(&[&stuck], |_| {});
        let notifier = Arc::clone(&rig_stuck.notifier);
        let ended = tokio::task::spawn_blocking(move || {
            notifier.wait_for_retractions(Duration::from_millis(10))
        })
        .await
        .expect("the thread ends");
        assert!(!ended);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn with_no_bark_channel_a_withdrawal_is_silent_and_the_wait_is_over() {
        let rig = rig(&[], |_| {});
        rig.notifier.retract("t-1", None);
        let notifier = Arc::clone(&rig.notifier);
        let ended = tokio::task::spawn_blocking(move || {
            notifier.retract("t-1", Some(Duration::from_millis(10)));
            notifier.wait_for_retractions(Duration::from_millis(10))
        })
        .await
        .expect("the thread ends");
        assert!(ended);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn after_the_shutdown_no_new_task_is_sent_and_a_withdrawal_does_nothing() {
        let bark = Spy::new(NotificationType::Bark);
        let rig = rig(&[&bark], |_| {});
        rig.notifier.shutdown().await;
        new_task(&rig.notifier, "t-1", "Ship it?", "en").await;
        rig.notifier.retract("t-1", None);
        assert!(bark.events().is_empty());
        assert!(bark.background().is_empty());
    }
}
