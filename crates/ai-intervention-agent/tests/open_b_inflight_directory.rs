//! Where the in-flight file goes, and that a directory that cannot take it never stops a send.
//!
//! Locks `tests/test_notification_inflight_real_directory_r794.py` (9 cases). The vector
//! `notify_manager` plays the life of the file byte for byte, but the recorder hands the manager
//! a folder that works. It cannot say which folder the program picks, and it never plays a
//! folder that fails. These tests do both, and they play the life of the file once more with a
//! real event that a channel holds.
//!
//! Where each case is locked:
//!
//! - `test_it_is_the_directory_of_the_config_file`:
//!   `the_mcp_process_keeps_the_file_beside_its_config_file` builds the notifier of the MCP
//!   process on a config file in a folder of its own, and
//!   `the_web_ui_keeps_the_file_beside_its_config_file` starts the real Web UI process on one.
//! - `test_the_process_wide_config_manager_gives_a_directory`: the same two tests. Nothing is
//!   patched. The Web UI finds its config file as it does in production.
//! - `test_a_config_manager_without_a_file_gives_none`:
//!   `a_config_without_a_file_gives_the_manager_no_folder`.
//! - `test_a_failing_config_manager_gives_none` and
//!   `test_without_the_config_module_there_is_no_directory`: n/a. A config handle cannot fail
//!   when it is asked for its path, and the notification module is not an optional import.
//! - `test_the_file_exists_while_the_event_is_in_flight_and_is_gone_after`: the first MCP test.
//! - `test_a_restart_after_a_crash_sees_what_was_in_flight`:
//!   `a_restart_after_a_crash_sees_what_was_in_flight`.
//! - `test_two_events_in_flight_and_one_finishes`:
//!   `two_events_in_flight_and_one_finishes_leave_the_other_on_disk`.
//! - `test_a_directory_that_cannot_be_written_never_hurts_the_notification`:
//!   `a_folder_that_cannot_be_written_never_hurts_a_send`, which plays the folder as Python does
//!   with a file in its place, and `a_folder_without_write_permission_never_hurts_a_send`.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ai_intervention_agent::clock::SystemClock;
use ai_intervention_agent::config::{Config, ConfigHandle, NotificationConfig};
use ai_intervention_agent::mcp::notifier::ManagerNotifier;
use ai_intervention_agent::notify::inflight::FILE_NAME;
use ai_intervention_agent::notify::manager::{NotificationManager, NotificationRequest};
use ai_intervention_agent::notify::models::{NotificationEvent, NotificationType};
use ai_intervention_agent::notify::providers::{Delivery, NotificationProvider, ProviderError};
use ai_intervention_agent::notify::settings::SettingsHandle;
use futures_util::future::BoxFuture;
use serde_json::{Map, Value, json};
use tokio::runtime::Handle;
use tokio::sync::Notify;

/// How long a test waits for something that must happen. A debug build on a busy machine is slow.
const LIMIT: Duration = Duration::from_secs(30);

/// A channel that holds the send until the test lets it go.
struct Blocking {
    kind: NotificationType,
    entered: Notify,
    release: Notify,
}

impl Blocking {
    fn new(kind: NotificationType) -> Arc<Self> {
        Arc::new(Self {
            kind,
            entered: Notify::new(),
            release: Notify::new(),
        })
    }

    async fn is_asked_to_send(&self) {
        tokio::time::timeout(LIMIT, self.entered.notified())
            .await
            .expect("the channel was never asked to send");
    }
}

impl NotificationProvider for Blocking {
    fn notification_type(&self) -> NotificationType {
        self.kind
    }

    fn send<'a>(
        &'a self,
        _event: &'a NotificationEvent,
    ) -> BoxFuture<'a, Result<Delivery, ProviderError>> {
        Box::pin(async move {
            self.entered.notify_one();
            self.release.notified().await;
            Ok(Delivery::sent())
        })
    }
}

/// A channel that delivers at once and writes down what it was given.
#[derive(Default)]
struct Records {
    titles: Mutex<Vec<String>>,
}

impl NotificationProvider for Records {
    fn notification_type(&self) -> NotificationType {
        NotificationType::Web
    }

    fn send<'a>(
        &'a self,
        event: &'a NotificationEvent,
    ) -> BoxFuture<'a, Result<Delivery, ProviderError>> {
        self.titles
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(event.title.clone());
        Box::pin(std::future::ready(Ok(Delivery::sent())))
    }
}

/// An immediate notification on one channel, sent from a task so that the test can look while the
/// channel holds it.
fn send_in_background(
    manager: &NotificationManager,
    kind: NotificationType,
    title: &str,
) -> tokio::task::JoinHandle<String> {
    let manager = manager.clone();
    let mut request = NotificationRequest::new(title, "the channel has not answered yet");
    request.types = Some(vec![kind]);
    request.metadata = Map::from_iter([("task_id".to_owned(), json!("t-1"))]);
    tokio::spawn(async move { manager.send_notification(request).await })
}

/// The events that the file holds now.
fn events_in(path: &Path) -> Vec<Value> {
    let text = fs::read_to_string(path).expect("an event is in flight but nothing is on disk");
    let data: Value = serde_json::from_str(&text).expect("the file is JSON");
    data["events"]
        .as_array()
        .cloned()
        .expect("events is a list")
}

fn titles(events: &[Value]) -> Vec<&str> {
    events
        .iter()
        .map(|event| event["title"].as_str().expect("a title"))
        .collect()
}

fn inflight_count(manager: &NotificationManager) -> Value {
    manager.get_status()["inflight_persisted_count"].clone()
}

/// A config file in a folder of its own, opened as the program opens it. The folder is not the
/// working directory, the home or the temporary directory, so a file in any of those is wrong.
fn config_in(root: &Path) -> (Arc<ConfigHandle>, PathBuf) {
    let conf = root.join("conf");
    fs::create_dir(&conf).expect("the folder of the config file");
    let file = conf.join("config.toml");
    let handle = ConfigHandle::open(file.to_str().expect("a UTF-8 path"));
    (handle, conf)
}

fn notifier_of(handle: &Arc<ConfigHandle>) -> ManagerNotifier {
    ManagerNotifier::for_process(handle, Arc::new(SystemClock::new()), Handle::current())
}

fn manager_in(dir: &Path) -> NotificationManager {
    NotificationManager::new(
        SettingsHandle::new(NotificationConfig::default()),
        Arc::new(SystemClock::new()),
        Some(dir),
    )
}

fn root() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("aiia-inflight-dir-")
        .tempdir()
        .expect("a temp dir")
}

#[tokio::test]
async fn the_mcp_process_keeps_the_file_beside_its_config_file() {
    let root = root();
    let (handle, conf) = config_in(root.path());
    let notifier = notifier_of(&handle);
    let channel = Blocking::new(NotificationType::Web);
    notifier
        .manager()
        .register_provider(NotificationType::Web, channel.clone());
    let path = conf.join(FILE_NAME);
    assert!(!path.exists(), "the file is there before any event");

    let sender = send_in_background(notifier.manager(), NotificationType::Web, "in flight");
    channel.is_asked_to_send().await;
    let events = events_in(&path);
    let count = inflight_count(notifier.manager());
    channel.release.notify_one();
    sender.await.expect("the send ends");

    assert_eq!(titles(&events), ["in flight"]);
    assert_eq!(events[0]["metadata"], json!({"task_id": "t-1"}));
    assert_eq!(count, json!(1));
    assert!(!path.exists(), "the file outlived the event");
    assert_eq!(inflight_count(notifier.manager()), json!(0));
    if let Some(manager) = handle.manager() {
        manager.shutdown();
    }
}

#[tokio::test]
async fn a_restart_after_a_crash_sees_what_was_in_flight() {
    let root = root();
    let (handle, conf) = config_in(root.path());
    let notifier = notifier_of(&handle);
    let channel = Blocking::new(NotificationType::Web);
    notifier
        .manager()
        .register_provider(NotificationType::Web, channel.clone());

    let sender = send_in_background(notifier.manager(), NotificationType::Web, "in flight");
    channel.is_asked_to_send().await;
    // A new process opens the same config file and reads the folder as it starts.
    let again = ConfigHandle::open(conf.join("config.toml").to_str().expect("a UTF-8 path"));
    let restarted = notifier_of(&again);
    let seen = restarted.manager().get_status()["inflight_seen_at_startup"].clone();
    channel.release.notify_one();
    sender.await.expect("the send ends");

    let seen = seen.as_array().expect("a list of events");
    assert_eq!(titles(seen), ["in flight"]);
    assert_eq!(seen[0]["metadata"], json!({"task_id": "t-1"}));
    for handle in [&handle, &again] {
        if let Some(manager) = handle.manager() {
            manager.shutdown();
        }
    }
}

#[tokio::test]
async fn two_events_in_flight_and_one_finishes_leave_the_other_on_disk() {
    let root = root();
    let manager = manager_in(root.path());
    let path = root.path().join(FILE_NAME);
    let first = Blocking::new(NotificationType::Web);
    let second = Blocking::new(NotificationType::Sound);
    manager.register_provider(NotificationType::Web, first.clone());
    manager.register_provider(NotificationType::Sound, second.clone());

    let sender_one = send_in_background(&manager, NotificationType::Web, "first");
    first.is_asked_to_send().await;
    let sender_two = send_in_background(&manager, NotificationType::Sound, "second");
    second.is_asked_to_send().await;
    let both = events_in(&path);
    first.release.notify_one();
    sender_one.await.expect("the first send ends");
    let one_left = events_in(&path);
    second.release.notify_one();
    sender_two.await.expect("the second send ends");

    assert_eq!(titles(&both), ["first", "second"]);
    assert_eq!(titles(&one_left), ["second"]);
    assert!(!path.exists(), "the file outlived the events");
}

#[tokio::test]
async fn a_config_without_a_file_gives_the_manager_no_folder() {
    let config = Arc::new(ConfigHandle::new(Config::default()));
    let notifier = notifier_of(&config);
    let channel = Blocking::new(NotificationType::Web);
    notifier
        .manager()
        .register_provider(NotificationType::Web, channel.clone());

    let sender = send_in_background(notifier.manager(), NotificationType::Web, "in flight");
    channel.is_asked_to_send().await;
    // The test process runs in the folder of the crate. The look comes before the release, and the
    // checks after it, so that a file that a fault wrote there is also taken away by the event.
    let in_the_working_directory = Path::new(FILE_NAME).exists();
    let count = inflight_count(notifier.manager());
    channel.release.notify_one();
    sender.await.expect("the send ends");

    assert!(
        !in_the_working_directory,
        "a config without a file must not put the file in the working directory"
    );
    assert_eq!(count, json!(1), "the event is still counted in memory");
    assert_eq!(inflight_count(notifier.manager()), json!(0));
}

/// Python makes the folder a regular file, so that creating it and writing in it both fail.
#[tokio::test]
async fn a_folder_that_cannot_be_written_never_hurts_a_send() {
    let root = root();
    let blocker = root.path().join("not-a-directory");
    fs::write(&blocker, "").expect("a file in the place of a folder");
    let manager = manager_in(&blocker.join("conf"));
    let records = Arc::new(Records::default());
    manager.register_provider(NotificationType::Web, records.clone());

    let mut request = NotificationRequest::new("still delivered", "persistence is best effort");
    request.types = Some(vec![NotificationType::Web]);
    let event_id = manager.send_notification(request).await;

    assert!(!event_id.is_empty());
    assert_eq!(
        *records
            .titles
            .lock()
            .unwrap_or_else(PoisonError::into_inner),
        ["still delivered"]
    );
    let status = manager.get_status();
    assert_eq!(status["stats"]["events_succeeded"], json!(1));
    assert_eq!(inflight_count(&manager), json!(0));
    let names: Vec<_> = fs::read_dir(root.path())
        .expect("read the folder")
        .map(|entry| entry.expect("an entry").file_name())
        .collect();
    assert_eq!(names, ["not-a-directory"], "nothing was left behind");
}

/// The folder is there and the owner may not write in it.
#[cfg(unix)]
#[tokio::test]
async fn a_folder_without_write_permission_never_hurts_a_send() {
    use std::os::unix::fs::PermissionsExt;

    if rustix::process::geteuid().is_root() {
        return; // root writes anywhere
    }
    let root = root();
    let folder = root.path().join("read-only");
    fs::create_dir(&folder).expect("a folder");
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).expect("chmod 555");
    let manager = manager_in(&folder);
    let records = Arc::new(Records::default());
    manager.register_provider(NotificationType::Web, records.clone());

    let mut request = NotificationRequest::new("still delivered", "persistence is best effort");
    request.types = Some(vec![NotificationType::Web]);
    let event_id = manager.send_notification(request).await;

    // The mode comes back before the checks, so that the folder can be removed.
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).expect("chmod 755");
    assert!(!event_id.is_empty());
    assert_eq!(
        *records
            .titles
            .lock()
            .unwrap_or_else(PoisonError::into_inner),
        ["still delivered"]
    );
    assert_eq!(manager.get_status()["stats"]["events_succeeded"], json!(1));
    assert_eq!(fs::read_dir(&folder).expect("read the folder").count(), 0);
}

#[cfg(unix)]
mod ports;

#[cfg(unix)]
mod real_process {
    use std::fs::File;
    use std::process::{Child, Command, Stdio};
    use std::time::Instant;

    use aiia_contract::fake_bark::{FakeBark, Reply};

    use super::*;

    /// How long the push waits at the stand-in server. The event is in flight for that long.
    const PUSH_DELAY_MS: u64 = 6000;

    struct WebUi {
        child: Child,
        port: u16,
        log: PathBuf,
        client: reqwest::Client,
    }

    impl Drop for WebUi {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    /// A port for a start. `ports` explains why it is not a `bind("127.0.0.1:0")` that is dropped.
    fn free_port() -> u16 {
        crate::ports::free_port()
    }

    impl WebUi {
        /// The binary as `web`, with nothing from this environment but what it needs. The
        /// working directory, the home and the temporary directory are folders of their own,
        /// and the config file is in a fourth.
        async fn start(root: &Path, config_file: &Path) -> Self {
            let (cwd, home, tmp) = (root.join("cwd"), root.join("home"), root.join("tmp"));
            for folder in [&cwd, &home, &tmp] {
                fs::create_dir(folder).expect("a folder");
            }
            let port = free_port();
            let log = root.join("web.log");
            let port_text = port.to_string();
            let child = Command::new(env!("CARGO_BIN_EXE_ai-intervention-agent"))
                .args(["web", "--prompt", "", "--predefined-options", ""])
                .args(["--host", "127.0.0.1", "--port", port_text.as_str()])
                .env_clear()
                .env("PATH", std::env::var_os("PATH").unwrap_or_default())
                .env("HOME", &home)
                .env("TMPDIR", &tmp)
                .env("LANG", "en_US.UTF-8")
                .env("NO_COLOR", "1")
                .env("AI_INTERVENTION_AGENT_CONFIG_FILE", config_file)
                .current_dir(&cwd)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::from(File::create(&log).expect("a log")))
                .spawn()
                .expect("the binary starts");
            let mut web = Self {
                child,
                port,
                log,
                client: reqwest::Client::builder()
                    .no_proxy()
                    .timeout(LIMIT)
                    .build()
                    .expect("a client"),
            };
            let deadline = Instant::now() + LIMIT;
            while !web.healthy().await {
                assert!(
                    matches!(web.child.try_wait(), Ok(None)) && Instant::now() < deadline,
                    "the Web UI did not start:\n{}",
                    web.log_tail()
                );
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            web
        }

        fn url(&self, path: &str) -> String {
            format!("http://127.0.0.1:{}{path}", self.port)
        }

        async fn healthy(&self) -> bool {
            match self.client.get(self.url("/api/health")).send().await {
                Ok(answer) => answer.status() == 200,
                Err(_) => false,
            }
        }

        fn log_tail(&self) -> String {
            let text = fs::read_to_string(&self.log).unwrap_or_default();
            let start = text.len().saturating_sub(2000);
            text.get(start..).unwrap_or_default().to_owned()
        }
    }

    #[tokio::test]
    async fn the_web_ui_keeps_the_file_beside_its_config_file() {
        let root = root();
        let conf = root.path().join("conf");
        fs::create_dir(&conf).expect("the folder of the config file");
        let bark = FakeBark::start(vec![Reply {
            delay_ms: PUSH_DELAY_MS,
            ..Reply::success()
        }])
        .expect("a stand-in Bark server");
        let config_file = conf.join("config.toml");
        fs::write(
            &config_file,
            format!(
                "[notification]\nenabled = true\nweb_enabled = false\nsound_enabled = false\n\
                 system_enabled = false\nbark_enabled = true\nbark_url = \"{}/push\"\n\
                 bark_device_key = \"KEY\"\n",
                bark.base_url()
            ),
        )
        .expect("write the config file");
        let web = WebUi::start(root.path(), &config_file).await;

        // The self-test sends one push and answers when the push is done.
        let answer = tokio::spawn({
            let client = web.client.clone();
            let url = web.url("/api/system/notifications/test");
            async move {
                client
                    .post(url)
                    .json(&json!({"provider": "bark", "title": "in flight in the web ui"}))
                    .send()
                    .await
            }
        });
        let path = conf.join(FILE_NAME);
        let deadline = Instant::now() + LIMIT;
        while !path.exists() {
            assert!(
                Instant::now() < deadline,
                "no in-flight file beside the config file:\n{}",
                web.log_tail()
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let events = events_in(&path);
        let strays: Vec<_> = ["cwd", "home", "tmp"]
            .into_iter()
            .filter(|folder| root.path().join(folder).join(FILE_NAME).exists())
            .collect();
        let answer = answer
            .await
            .expect("the request task ends")
            .expect("the Web UI answers");

        assert_eq!(titles(&events), ["in flight in the web ui"]);
        assert_eq!(
            strays,
            Vec::<&str>::new(),
            "the file is in the wrong folder"
        );
        assert_eq!(answer.status(), 200);
        assert_eq!(bark.seen().len(), 1, "one push reached the stand-in server");
        assert!(!path.exists(), "the file outlived the event");
    }
}
