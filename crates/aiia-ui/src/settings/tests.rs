//! Tests of the manager against the fake page and the doubles of the seams.
//!
//! Each test names a behavior of `settings-manager.js`. The rules themselves (what a box means,
//! what is sent) are tested in `aiia-ui-core`. These tests are about the sequence: which request
//! goes out when, which one is dropped for a newer one, what is shown and when.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use aiia_ui_core::lang::Lang;
use aiia_ui_core::settings_rules::dialog::Focusable;
use aiia_ui_core::settings_rules::status::Permission;
use aiia_ui_core::settings_rules::{Focus, PromptKind, RowAction, STORAGE_KEY, Settings};
use aiia_ui_core::status::StatusKind;
use aiia_ui_web::dom::TrustedHtml;
use aiia_ui_web::http::{Body, HttpError, RoutedHttp};
use aiia_ui_web::storage::Store;
use leptos::prelude::*;
use leptos::reactive::owner::Owner;
use serde_json::{Value, json};

use super::fake::{DIALOG_IDS, FakePage};
use super::manager::{
    BASE_LOOPBACK, BASE_OK, BASE_SUGGEST_LAN, BASE_SUGGEST_NO_LAN, BASE_UNREACHABLE,
    ECHO_WINDOW_MS, FEEDBACK_DEBOUNCE_MS, Manager, NO_EDITOR_AVAILABLE, NO_SUPPORTED_EDITOR,
    OPEN_FAILED, OPENED_WITH, OPENING, REMOTE_BLOCKED, RESET_CONFIRM, RESET_FEEDBACK_CONFIRM,
};
use super::page::{BINDINGS, BoxField, KeyInfo, SettingsPage, Where};
use crate::app_ctx::{AppCtx, Handles};
use crate::i18n::SwitchEvent;
use crate::seams::doubles::{
    EchoProbe, EchoTranslate, FakeNotifyControl, RecordingLive, RecordingStatus,
};
use crate::seams::{CustomSoundMeta, PickedFile, SoundSave, TestOutcome};

mod gap_page_c;
mod gap_page_c_language;

/// The old script, which the fallback sentences must match.
const OLD_SCRIPT: &str =
    include_str!("../../../../src/ai_intervention_agent/static/js/settings-manager.js");

const NOTIFY_GET: &str = "/api/get-notification-config";
const NOTIFY_SET: &str = "/api/update-notification-config";
const FEEDBACK_GET: &str = "/api/get-feedback-prompts";
const FEEDBACK_SET: &str = "/api/update-feedback-config";
const FEEDBACK_RESET: &str = "/api/reset-feedback-config";
const INFO: &str = "/api/system/open-config-file/info";
const OPEN: &str = "/api/system/open-config-file";
const BASE: &str = "/api/system/network-base-url-status";
const BARK_TEST: &str = "/api/test-bark";
const LANGUAGE: &str = "/api/update-language";

/// The answer of the server for the notification settings, in the spelling of the server.
fn server_config(overrides: Value) -> String {
    let mut config = json!({
        "enabled": true,
        "web_enabled": true,
        "auto_request_permission": true,
        "sound_enabled": true,
        "sound_mute": false,
        "sound_volume": 80,
        "mobile_optimized": true,
        "mobile_vibrate": true,
        "bark_enabled": false,
        "bark_url": "https://api.day.app/push",
        "bark_device_key": "",
        "bark_icon": "",
        "bark_action": "none",
        "bark_url_template": "{base_url}/?task_id={task_id}",
    });
    if let (Some(base), Some(extra)) = (config.as_object_mut(), overrides.as_object()) {
        for (key, value) in extra {
            base.insert(key.clone(), value.clone());
        }
    }
    json!({ "status": "success", "config": config }).to_string()
}

fn feedback_config(config: &Value) -> String {
    json!({ "status": "success", "config": config }).to_string()
}

fn default_feedback() -> Value {
    json!({
        "frontend_countdown": 240,
        "resubmit_prompt": "Keep going",
        "prompt_suffix": "Thanks",
        "resubmit_followups": ["next", "after"],
        "resubmit_mode": "escalate",
        "prompt_suffix_presets": [{ "phase": "first", "label": "One", "suffix": "s1" }],
    })
}

/// The windows of the config echo that the dialog asked of the live seam, each with the number of
/// requests that had been sent by then.
type Windows = Rc<RefCell<Vec<(Option<f64>, usize)>>>;

/// A live seam that writes down how many requests had been sent when the echo was suppressed.
fn live_that_counts(http: Rc<RoutedHttp>) -> (Rc<RecordingLive>, Windows) {
    let seen: Windows = Rc::default();
    let sink = Rc::clone(&seen);
    let live = Rc::new(RecordingLive::default());
    *live.on_echo.borrow_mut() = Some(EchoProbe(Box::new(move |ms| {
        sink.borrow_mut().push((ms, http.requests().len()));
    })));
    (live, seen)
}

struct Rig {
    _owner: Owner,
    ctx: AppCtx,
    handles: Handles,
    page: Rc<FakePage>,
    manager: Rc<Manager>,
    status: Rc<RecordingStatus>,
    notify: Rc<FakeNotifyControl>,
    echo: Windows,
    text: Rc<EchoTranslate>,
}

impl Rig {
    fn new() -> Rig {
        let owner = Owner::new();
        let (ctx, handles) = owner.with(AppCtx::for_tests);
        let status = Rc::new(RecordingStatus::default());
        let notify = Rc::new(FakeNotifyControl::default());
        let (live, echo) = live_that_counts(Rc::clone(&handles.http));
        let text = Rc::new(EchoTranslate::default());
        ctx.update_seams(|seams| {
            seams.status = status.clone();
            seams.notify_control = notify.clone();
            seams.live = live.clone();
            seams.translate = text.clone();
        });
        handles
            .http
            .answer(NOTIFY_GET, 200, &server_config(json!({})))
            .answer(NOTIFY_SET, 200, r#"{"status":"success"}"#)
            .answer(FEEDBACK_GET, 200, &feedback_config(&default_feedback()))
            .answer(FEEDBACK_SET, 200, r#"{"status":"success"}"#)
            .answer(
                FEEDBACK_RESET,
                200,
                r#"{"status":"success","defaults":{"frontend_countdown":240,"resubmit_prompt":"","prompt_suffix":"","resubmit_followups":[],"resubmit_mode":"escalate","prompt_suffix_presets":[]}}"#,
            )
            .answer(
                INFO,
                200,
                r#"{"success":true,"editor":"Cursor","editor_available":true,"system_fallback_available":false}"#,
            )
            .answer(
                OPEN,
                200,
                r#"{"success":true,"path":"/home/u/config.toml","editor":"Cursor"}"#,
            )
            .answer(
                BASE,
                200,
                r#"{"success":true,"is_loopback":false,"effective_base_url":"http://192.168.1.5:8080","recommendation":"ok"}"#,
            )
            .answer(BARK_TEST, 200, r#"{"status":"success","message":"Sent"}"#)
            .answer(LANGUAGE, 200, r#"{"status":"success","persisted":true}"#);
        let page = FakePage::with_dialog();
        let manager = Manager::new(ctx, page.clone());
        Rig {
            _owner: owner,
            ctx,
            handles,
            page,
            manager,
            status,
            notify,
            echo,
            text,
        }
    }

    /// A rig whose manager has started and finished its first reading.
    fn booted() -> Rig {
        let rig = Rig::new();
        rig.manager.boot();
        rig.handles.settle();
        rig
    }

    fn statuses(&self) -> Vec<(String, StatusKind)> {
        self.status.messages.borrow().clone()
    }

    fn last_status(&self) -> Option<(String, StatusKind)> {
        self.statuses().last().cloned()
    }

    fn urls(&self) -> Vec<String> {
        self.handles
            .http
            .requests()
            .iter()
            .map(|request| request.url.clone())
            .collect()
    }

    /// The JSON bodies that were sent to `url`, in order.
    fn posts(&self, url: &str) -> Vec<Value> {
        self.handles
            .http
            .requests()
            .iter()
            .filter(|request| request.url == url)
            .map(|request| match &request.body {
                Body::Json(text) => serde_json::from_str(text).unwrap_or(Value::Null),
                _ => Value::Null,
            })
            .collect()
    }

    fn settings(&self) -> Settings {
        self.ctx.settings.get_untracked()
    }

    fn open(&self) {
        self.page.click("settings-btn");
        self.handles.settle();
    }

    fn spawn(&self, task: impl Future<Output = ()> + 'static) {
        self.ctx.spawner().spawn(Box::pin(task));
    }
}

fn key(name: &str) -> KeyInfo {
    KeyInfo {
        key: name.to_owned(),
        is_composing: false,
        key_code: 0,
        shift: false,
    }
}

fn network(url: &str, reason: &str) -> HttpError {
    HttpError::Network {
        url: url.to_owned(),
        reason: reason.to_owned(),
    }
}

// --- the table of listeners and the sentences

#[test]
fn every_listener_of_the_table_sits_on_an_element_of_the_dialog() {
    for binding in BINDINGS {
        if let Where::Element(id) = binding.at {
            assert!(
                DIALOG_IDS.contains(&id),
                "{id} is not an element of the dialog"
            );
        }
    }
}

#[test]
fn every_fallback_sentence_is_in_the_old_script_word_for_word() {
    for sentence in [
        RESET_CONFIRM,
        RESET_FEEDBACK_CONFIRM,
        REMOTE_BLOCKED,
        NO_EDITOR_AVAILABLE,
        NO_SUPPORTED_EDITOR,
        OPENING,
        OPEN_FAILED,
        OPENED_WITH,
        BASE_OK,
        BASE_LOOPBACK,
        BASE_UNREACHABLE,
        BASE_SUGGEST_LAN,
        BASE_SUGGEST_NO_LAN,
        "Hide Device Key",
        "Show Device Key",
        "Copied",
        "Copy failed",
        "Copy LAN address",
    ] {
        assert!(
            OLD_SCRIPT.contains(&format!("\"{sentence}\"")),
            "{sentence} is not in settings-manager.js"
        );
    }
}

// --- load and apply

#[test]
fn boot_reads_both_settings_applies_them_and_opens_the_gate_after_the_first_reading() {
    let rig = Rig::new();
    rig.handles.http.answer(
        NOTIFY_GET,
        200,
        &server_config(json!({ "sound_volume": 35, "bark_enabled": true, "bark_device_key": "k" })),
    );
    rig.handles.http.hold(NOTIFY_GET);
    rig.manager.boot();
    let gate = rig.manager.gate();
    assert!(!crate::seams::SettingsApplied::is_applied(&gate));
    assert!(!rig.manager.is_initialized());
    rig.handles.http.release(NOTIFY_GET);
    rig.handles.settle();
    assert!(crate::seams::SettingsApplied::is_applied(&gate));
    assert!(rig.manager.is_initialized());
    let settings = rig.settings();
    assert_eq!(settings.sound_volume, 35.0);
    assert!(settings.bark_enabled);
    let configs = rig.notify.configs.borrow();
    assert_eq!(configs.len(), 1);
    assert!((configs[0].sound_volume - 0.35).abs() < 1e-9);
    // `init` issues the four reads in this order, and the apply does not post.
    assert_eq!(rig.urls(), [NOTIFY_GET, FEEDBACK_GET, INFO, BASE]);
    assert_eq!(rig.page.wired(), 1);
}

#[test]
fn a_waiter_on_the_gate_is_woken_when_it_opens() {
    let rig = Rig::new();
    rig.handles.http.hold(NOTIFY_GET);
    rig.manager.boot();
    let woke = Rc::new(Cell::new(false));
    let flag = Rc::clone(&woke);
    let waiting = crate::seams::SettingsApplied::wait(&rig.manager.gate());
    rig.spawn(async move {
        waiting.await;
        flag.set(true);
    });
    rig.handles.settle();
    assert!(!woke.get());
    rig.handles.http.release(NOTIFY_GET);
    rig.handles.settle();
    assert!(woke.get());
}

#[test]
fn a_failed_server_read_falls_back_to_the_saved_copy_and_warns() {
    let rig = Rig::new();
    rig.handles
        .http
        .fail(NOTIFY_GET, network(NOTIFY_GET, "offline"));
    let stored = Settings {
        sound_volume: 12.0,
        bark_device_key: "saved".to_owned(),
        ..Settings::default()
    };
    rig.handles.local.set(STORAGE_KEY, &stored.storage_text());
    rig.manager.boot();
    rig.handles.settle();
    assert_eq!(rig.settings().sound_volume, 12.0);
    assert_eq!(rig.settings().bark_device_key, "saved");
    assert_eq!(
        rig.page.warnings(),
        ["Load settings from server failed; falling back to localStorage: offline"]
    );
}

#[test]
fn a_server_that_says_no_falls_back_without_a_warning() {
    let rig = Rig::new();
    rig.handles.http.answer(NOTIFY_GET, 500, "{}");
    rig.manager.boot();
    rig.handles.settle();
    assert_eq!(rig.settings(), Settings::default());
    assert!(rig.page.warnings().is_empty());
}

#[test]
fn an_answer_with_no_json_warns_with_the_message_of_the_browser() {
    let rig = Rig::new();
    rig.handles.http.answer(NOTIFY_GET, 200, "<html>");
    rig.manager.boot();
    rig.handles.settle();
    let warnings = rig.page.warnings();
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].starts_with(
        "Load settings from server failed; falling back to localStorage: Unexpected token in JSON"
    ));
}

#[test]
fn a_saved_copy_that_is_no_json_warns_when_the_server_gave_nothing() {
    let rig = Rig::new();
    rig.handles.http.answer(NOTIFY_GET, 500, "{}");
    rig.handles.local.set(STORAGE_KEY, "{broken");
    rig.manager.boot();
    rig.handles.settle();
    assert_eq!(rig.settings(), Settings::default());
    let warnings = rig.page.warnings();
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].starts_with("Load settings failed; using defaults: "));
}

#[test]
fn a_saved_copy_is_not_read_and_so_not_judged_when_the_server_gave_settings() {
    let rig = Rig::new();
    rig.handles.local.set(STORAGE_KEY, "{broken");
    rig.manager.boot();
    rig.handles.settle();
    assert!(rig.page.warnings().is_empty());
}

#[test]
fn a_saved_copy_is_judged_when_the_server_said_no_with_a_good_status() {
    // The answer is an object, but it is not a success, so the old script went on to the copy.
    let rig = Rig::new();
    rig.handles
        .http
        .answer(NOTIFY_GET, 200, r#"{"status":"error","message":"no"}"#);
    rig.handles.local.set(STORAGE_KEY, "{broken");
    rig.manager.boot();
    rig.handles.settle();
    assert_eq!(rig.settings(), Settings::default());
    let warnings = rig.page.warnings();
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].starts_with("Load settings failed; using defaults: "));
}

#[test]
fn a_null_answer_for_the_settings_warns_with_the_failed_read_and_falls_back() {
    let rig = Rig::new();
    rig.handles.http.answer(NOTIFY_GET, 200, "null");
    let stored = Settings {
        sound_volume: 12.0,
        ..Settings::default()
    };
    rig.handles.local.set(STORAGE_KEY, &stored.storage_text());
    rig.manager.boot();
    rig.handles.settle();
    assert_eq!(rig.settings().sound_volume, 12.0);
    assert_eq!(
        rig.page.warnings(),
        [
            "Load settings from server failed; falling back to localStorage: Cannot read properties of null (reading 'status')"
        ]
    );
}

#[test]
fn a_success_with_no_config_warns_with_the_property_it_failed_on_and_falls_back() {
    for (answer, thing) in [
        (r#"{"status":"success"}"#, "undefined"),
        (r#"{"status":"success","config":null}"#, "null"),
    ] {
        let rig = Rig::new();
        rig.handles.http.answer(NOTIFY_GET, 200, answer);
        rig.manager.boot();
        rig.handles.settle();
        assert_eq!(rig.settings(), Settings::default(), "{answer}");
        assert_eq!(
            rig.page.warnings(),
            [format!(
                "Load settings from server failed; falling back to localStorage: Cannot read properties of {thing} (reading 'enabled')"
            )],
            "{answer}"
        );
    }
}

#[test]
fn a_config_that_is_no_object_gives_the_defaults_and_no_warning() {
    // `"x".enabled` is `undefined` in the old script, so nothing throws.
    for answer in [
        r#"{"status":"success","config":"x"}"#,
        r#"{"status":"success","config":5}"#,
    ] {
        let rig = Rig::new();
        rig.handles.http.answer(NOTIFY_GET, 200, answer);
        rig.manager.boot();
        rig.handles.settle();
        assert_eq!(rig.settings(), Settings::default(), "{answer}");
        assert!(rig.page.warnings().is_empty(), "{answer}");
    }
}

#[test]
fn init_runs_once_and_callers_that_come_while_it_runs_wait_for_it() {
    let rig = Rig::new();
    rig.handles.http.hold(NOTIFY_GET);
    let done = Rc::new(Cell::new(0));
    for future in [rig.manager.init(), rig.manager.init()] {
        let done = Rc::clone(&done);
        rig.spawn(async move {
            future.await;
            done.set(done.get() + 1);
        });
    }
    rig.handles.settle();
    assert_eq!(done.get(), 0);
    rig.handles.http.release(NOTIFY_GET);
    rig.handles.settle();
    assert_eq!(done.get(), 2);
    assert_eq!(rig.handles.http.count(NOTIFY_GET), 1);
    // A later call is already done and asks for nothing.
    let later = rig.manager.init();
    rig.spawn(later);
    rig.handles.settle();
    assert_eq!(rig.handles.http.count(NOTIFY_GET), 1);
}

#[test]
fn a_page_without_the_dialog_still_loads_and_applies() {
    let owner = Owner::new();
    let (ctx, handles) = owner.with(AppCtx::for_tests);
    let notify = Rc::new(FakeNotifyControl::default());
    ctx.update_seams(|seams| seams.notify_control = notify.clone());
    handles
        .http
        .answer(
            NOTIFY_GET,
            200,
            &server_config(json!({ "sound_mute": true })),
        )
        .answer(FEEDBACK_GET, 200, &feedback_config(&default_feedback()));
    let page = FakePage::new();
    let manager = Manager::new(ctx, page.clone());
    manager.boot();
    handles.settle();
    assert!(manager.is_initialized());
    assert!(ctx.settings.get_untracked().sound_mute);
    manager.update_ui();
    manager.update_feedback_ui();
    manager.update_status();
    manager.show_settings();
    handles.settle();
    manager.hide_settings();
    assert!(!page.panel_open());
}

// --- a change in a box

#[test]
fn a_change_is_saved_applied_and_sent_with_the_echo_suppressed_before_the_request() {
    let rig = Rig::booted();
    let before = rig.notify.configs.borrow().len();
    rig.page.toggle("sound-mute", true);
    rig.handles.settle();
    assert!(rig.settings().sound_mute);
    let stored = rig.handles.local.get(STORAGE_KEY).unwrap_or_default();
    assert!(stored.contains("\"soundMute\":true"), "{stored}");
    assert_eq!(rig.notify.configs.borrow().len(), before + 1);
    let posts = rig.posts(NOTIFY_SET);
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0]["soundMute"], json!(true));
    // The echo window is asked for once, with the five seconds, before the request is sent.
    let seen = rig.echo.borrow().clone();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].0, Some(f64::from(ECHO_WINDOW_MS)));
    assert_eq!(seen[0].1, rig.handles.http.requests().len() - 1);
    // A save that went well says nothing.
    assert!(rig.statuses().is_empty());
}

#[test]
fn the_volume_slider_shows_its_value_while_it_moves_and_saves_when_it_is_let_go() {
    let rig = Rig::booted();
    rig.page.type_into("sound-volume", "40");
    assert_eq!(
        rig.page.first_match_text(".volume-value").as_deref(),
        Some("40%")
    );
    assert!(rig.posts(NOTIFY_SET).is_empty());
    rig.page.edit("sound-volume", "42");
    rig.handles.settle();
    assert_eq!(rig.settings().sound_volume, 42.0);
    assert_eq!(
        rig.page.first_match_text(".volume-value").as_deref(),
        Some("42%")
    );
    assert_eq!(rig.posts(NOTIFY_SET).len(), 1);
}

#[test]
fn changes_made_while_a_save_is_on_its_way_are_sent_once_more_as_the_newest() {
    let rig = Rig::booted();
    rig.handles.http.hold(NOTIFY_SET);
    rig.page.toggle("sound-mute", true);
    rig.page.toggle("mobile-vibrate", false);
    rig.page.toggle("sound-notification-enabled", false);
    rig.page.toggle("notification-enabled", false);
    rig.handles.settle();
    // Only the first request left. The others wait for it.
    assert_eq!(rig.posts(NOTIFY_SET).len(), 1);
    rig.handles.http.release(NOTIFY_SET);
    rig.handles.settle();
    let posts = rig.posts(NOTIFY_SET);
    assert_eq!(posts.len(), 2);
    assert_eq!(posts[0]["soundMute"], json!(true));
    assert_eq!(posts[0]["enabled"], json!(true));
    assert_eq!(posts[1]["soundMute"], json!(true));
    assert_eq!(posts[1]["mobileVibrate"], json!(false));
    assert_eq!(posts[1]["soundEnabled"], json!(false));
    assert_eq!(posts[1]["enabled"], json!(false));
    // The echo is suppressed before each of the two requests.
    assert_eq!(rig.echo.borrow().len(), 2);
}

#[test]
fn a_refused_save_is_said_once_for_the_last_answer_of_a_run() {
    let rig = Rig::booted();
    rig.handles
        .http
        .answer(NOTIFY_SET, 500, r#"{"status":"error"}"#);
    rig.page.toggle("sound-mute", true);
    rig.handles.settle();
    assert_eq!(
        rig.statuses(),
        [(
            "settings.notificationConfigSaveFailed".to_owned(),
            StatusKind::Error
        )]
    );
    // The answer has no message, which the console prints as `undefined`. It is a warning, not
    // an error, because the call itself worked.
    assert_eq!(
        rig.page.warnings(),
        ["Sync notification config to server failed: undefined"]
    );
    assert!(rig.page.errors().is_empty());
}

#[test]
fn the_message_of_a_refused_save_goes_to_the_console() {
    let rig = Rig::booted();
    rig.handles.http.answer(
        NOTIFY_SET,
        400,
        r#"{"status":"error","message":"read only"}"#,
    );
    rig.page.toggle("sound-mute", true);
    rig.handles.settle();
    assert_eq!(
        rig.page.warnings(),
        ["Sync notification config to server failed: read only"]
    );
}

#[test]
fn a_null_answer_to_a_save_is_an_error_that_names_the_property() {
    let rig = Rig::booted();
    rig.handles.http.answer(NOTIFY_SET, 200, "null");
    rig.page.toggle("sound-mute", true);
    rig.handles.settle();
    rig.handles.http.answer(NOTIFY_SET, 500, "null");
    rig.page.toggle("sound-mute", false);
    rig.handles.settle();
    assert_eq!(
        rig.page.errors(),
        [
            "Sync notification config to server failed: Cannot read properties of null (reading 'status')",
            "Sync notification config to server failed: Cannot read properties of null (reading 'message')"
        ]
    );
}

#[test]
fn a_save_that_the_server_could_not_write_says_so() {
    let rig = Rig::booted();
    rig.handles
        .http
        .answer(NOTIFY_SET, 200, r#"{"status":"success","persisted":false}"#);
    rig.page.toggle("sound-mute", true);
    rig.handles.settle();
    assert_eq!(
        rig.last_status(),
        Some(("settings.configNotPersisted".to_owned(), StatusKind::Error))
    );
}

#[test]
fn a_save_that_does_not_reach_the_server_logs_an_error_and_says_so() {
    let rig = Rig::booted();
    rig.handles
        .http
        .fail(NOTIFY_SET, network(NOTIFY_SET, "Failed to fetch"));
    rig.page.toggle("sound-mute", true);
    rig.handles.settle();
    assert_eq!(
        rig.page.errors(),
        ["Sync notification config to server failed: Failed to fetch"]
    );
    assert!(rig.page.warnings().is_empty());
    assert_eq!(
        rig.last_status().map(|status| status.0),
        Some("settings.notificationConfigSaveFailed".to_owned())
    );
}

#[test]
fn the_link_fields_of_bark_show_only_when_a_tap_opens_a_link() {
    let rig = Rig::booted();
    rig.manager.update_ui();
    assert!(rig.page.hidden_of("bark-link-fields"));
    rig.page.edit("bark-action", "url");
    assert!(!rig.page.hidden_of("bark-link-fields"));
    rig.page.edit("bark-action", "none");
    assert!(rig.page.hidden_of("bark-link-fields"));
}

#[test]
fn the_volume_box_of_bark_shows_for_the_critical_level_only() {
    let rig = Rig::booted();
    rig.manager.update_ui();
    assert!(rig.page.hidden_of("bark-volume-item"));
    rig.page.edit("bark-level", "critical");
    assert!(!rig.page.hidden_of("bark-volume-item"));
    rig.page.edit("bark-level", "passive");
    assert!(rig.page.hidden_of("bark-volume-item"));
}

#[test]
fn a_bark_value_that_the_server_would_refuse_goes_back_with_a_warning_and_is_not_saved() {
    let rig = Rig::booted();
    rig.page.edit("bark-sound", "bad sound!");
    rig.handles.settle();
    assert_eq!(rig.page.value_of("bark-sound"), "");
    assert_eq!(
        rig.last_status(),
        Some(("status.barkSoundInvalid".to_owned(), StatusKind::Warning))
    );
    rig.page.edit("bark-image", "ftp://x");
    rig.handles.settle();
    assert_eq!(rig.page.value_of("bark-image"), "");
    assert_eq!(
        rig.last_status(),
        Some(("status.barkImageInvalid".to_owned(), StatusKind::Warning))
    );
    assert!(rig.posts(NOTIFY_SET).is_empty());
}

#[test]
fn a_number_is_cut_to_its_range_and_the_box_shows_what_is_kept() {
    let rig = Rig::booted();
    rig.page.edit("bark-volume", "42");
    assert_eq!(rig.page.value_of("bark-volume"), "10");
    rig.page.edit("bark-ttl", "99999999999");
    assert_eq!(rig.page.value_of("bark-ttl"), "31536000");
    rig.handles.settle();
    let posts = rig.posts(NOTIFY_SET);
    assert_eq!(posts.len(), 2);
    assert_eq!(posts[1]["barkVolume"], json!(10));
    assert_eq!(posts[1]["barkTtl"], json!(31_536_000));
}

#[test]
fn ticking_bark_shows_its_fields_and_clearing_it_hides_them_and_hides_the_key() {
    let rig = Rig::booted();
    rig.manager.update_ui();
    assert!(rig.page.hidden_of("bark-settings-fields"));
    rig.page.toggle("bark-notification-enabled", true);
    rig.handles.settle();
    assert!(!rig.page.hidden_of("bark-settings-fields"));
    rig.page.click("bark-device-key-toggle");
    assert_eq!(
        rig.page.attr_of("bark-device-key", "type").as_deref(),
        Some("text")
    );
    rig.page.toggle("bark-notification-enabled", false);
    rig.handles.settle();
    assert!(rig.page.hidden_of("bark-settings-fields"));
    assert_eq!(
        rig.page.attr_of("bark-device-key", "type").as_deref(),
        Some("password")
    );
}

#[test]
fn the_device_key_button_toggles_the_box_type_and_its_texts() {
    let rig = Rig::booted();
    rig.page.click("bark-device-key-toggle");
    assert_eq!(
        rig.page.attr_of("bark-device-key", "type").as_deref(),
        Some("text")
    );
    assert_eq!(
        rig.page
            .attr_of("bark-device-key-toggle", "data-state")
            .as_deref(),
        Some("shown")
    );
    assert_eq!(
        rig.page
            .attr_of("bark-device-key-toggle", "aria-label")
            .as_deref(),
        Some("Hide Device Key")
    );
    rig.page.click("bark-device-key-toggle");
    assert_eq!(
        rig.page.attr_of("bark-device-key", "type").as_deref(),
        Some("password")
    );
    assert_eq!(
        rig.page
            .attr_of("bark-device-key-toggle", "title")
            .as_deref(),
        Some("Show Device Key")
    );
}

// --- opening and closing

#[test]
fn the_gear_button_opens_the_dialog() {
    let rig = Rig::booted();
    rig.page.click("settings-btn");
    assert!(rig.page.panel_open());
}

#[test]
fn opening_shows_the_panel_notes_the_focus_listens_for_keys_and_focuses_after_fifty_ms() {
    let rig = Rig::booted();
    rig.page.focus_on(Some("settings-btn"));
    rig.page.click("settings-btn");
    assert!(rig.page.panel_open());
    assert!(rig.page.container_open());
    assert!(rig.page.inert());
    assert!(rig.page.keys_on());
    assert_eq!(
        rig.page.log()[..3],
        ["remember_focus", "show_panel", "listen_keys(true)"]
    );
    rig.handles.advance(49);
    assert_eq!(rig.page.active().as_deref(), Some("settings-btn"));
    rig.handles.advance(1);
    assert_eq!(rig.page.active().as_deref(), Some("settings-close-btn"));
}

#[test]
fn opening_twice_notes_the_focus_once_and_focuses_once() {
    let rig = Rig::booted();
    rig.page.focus_on(Some("settings-btn"));
    rig.page.click("settings-btn");
    rig.page.focus_on(Some("test-notification-btn"));
    rig.page.click("settings-btn");
    let count = |word: &str| {
        rig.page
            .log()
            .iter()
            .filter(|line| line.starts_with(word))
            .count()
    };
    assert_eq!(count("remember_focus"), 1);
    assert_eq!(count("show_panel"), 2);
    assert_eq!(count("listen_keys(true)"), 1);
    rig.handles.advance(100);
    assert_eq!(count("focus_first"), 1);
}

#[test]
fn opening_reads_both_settings_again_and_shows_them() {
    let rig = Rig::booted();
    rig.handles.http.answer(
        NOTIFY_GET,
        200,
        &server_config(json!({ "sound_volume": 61, "mobile_vibrate": false })),
    );
    rig.handles.http.answer(
        FEEDBACK_GET,
        200,
        &feedback_config(&json!({
            "frontend_countdown": 90,
            "resubmit_prompt": "Again",
            "prompt_suffix": "Bye",
            "resubmit_followups": ["x"],
            "resubmit_mode": "rotate",
            "prompt_suffix_presets": []
        })),
    );
    rig.open();
    assert_eq!(rig.handles.http.count(NOTIFY_GET), 2);
    assert_eq!(rig.page.value_of("sound-volume"), "61");
    assert_eq!(
        rig.page.first_match_text(".volume-value").as_deref(),
        Some("61%")
    );
    assert!(!rig.page.checked_of("mobile-vibrate"));
    assert_eq!(rig.page.value_of("feedback-countdown"), "90");
    assert_eq!(rig.page.value_of("feedback-resubmit-prompt"), "Again");
    assert_eq!(rig.page.value_of("feedback-prompt-suffix"), "Bye");
    assert_eq!(rig.page.value_of("feedback-resubmit-mode"), "rotate");
    assert_eq!(
        rig.page.rows_of(PromptKind::Followups),
        vec![vec!["x".to_owned()]]
    );
    assert!(rig.page.rows_of(PromptKind::Presets).is_empty());
    // The status rows are written last.
    assert!(
        rig.page
            .html_of("browser-support-status")
            .ends_with("env.supported")
    );
}

#[test]
fn an_edit_made_while_the_open_read_is_on_its_way_is_not_overwritten() {
    let rig = Rig::booted();
    rig.handles.http.answer(
        NOTIFY_GET,
        200,
        &server_config(json!({ "sound_volume": 61 })),
    );
    rig.handles.http.hold(NOTIFY_GET);
    rig.page.click("settings-btn");
    rig.page.toggle("sound-mute", true);
    rig.handles.settle();
    rig.handles.http.release(NOTIFY_GET);
    rig.handles.settle();
    // The 61 of the server was dropped: the edit of the person is newer.
    assert_eq!(rig.settings().sound_volume, 80.0);
    assert!(rig.settings().sound_mute);
    assert!(rig.page.checked_of("sound-mute"));
}

#[test]
fn a_feedback_edit_made_while_the_open_read_is_on_its_way_is_not_overwritten() {
    let rig = Rig::booted();
    rig.handles.http.answer(
        FEEDBACK_GET,
        200,
        &feedback_config(&json!({ "resubmit_prompt": "From the server" })),
    );
    rig.handles.http.hold(FEEDBACK_GET);
    rig.page.click("settings-btn");
    rig.page.type_into("feedback-resubmit-prompt", "typed");
    rig.handles.settle();
    rig.handles.http.release(FEEDBACK_GET);
    rig.handles.settle();
    assert_eq!(rig.manager.feedback_config().resubmit_prompt, "Keep going");
    assert_eq!(rig.page.value_of("feedback-resubmit-prompt"), "typed");
}

#[test]
fn escape_closes_the_dialog_stops_listening_and_gives_the_focus_back() {
    let rig = Rig::booted();
    rig.page.focus_on(Some("settings-btn"));
    rig.open();
    rig.page.focus_on(Some("test-bark-notification-btn"));
    assert!(!rig.page.press_key("Escape"));
    assert!(!rig.page.panel_open());
    assert!(!rig.page.container_open());
    assert!(!rig.page.inert());
    assert!(!rig.page.keys_on());
    assert_eq!(rig.page.active().as_deref(), Some("settings-btn"));
    // The next Escape goes nowhere.
    let count = rig.page.log().len();
    rig.page.press_key("Escape");
    assert_eq!(rig.page.log().len(), count);
}

#[test]
fn escape_during_composition_and_key_code_229_are_left_to_the_input_method() {
    let rig = Rig::booted();
    rig.open();
    let mut composing = key("Escape");
    composing.is_composing = true;
    rig.page.press(&composing);
    assert!(rig.page.panel_open());
    let mut late = key("Escape");
    late.key_code = 229;
    rig.page.press(&late);
    assert!(rig.page.panel_open());
    rig.page.press(&key("Escape"));
    assert!(!rig.page.panel_open());
}

/// The three marks that a browser puts on a key that belongs to an input method, as
/// `test_dialogs_leave_ime_keys_alone_r1042.py` lists them: `(name, isComposing, keyCode)`.
const IME_MARKS: [(&str, bool, u32); 3] = [
    ("inside the composition", true, 229),
    ("composition flag only", true, 0),
    ("Safari: key code 229 after compositionend", false, 229),
];

fn marked(name: &str, is_composing: bool, key_code: u32) -> KeyInfo {
    KeyInfo {
        is_composing,
        key_code,
        ..key(name)
    }
}

fn two_controls(rig: &Rig) {
    let shown = Focusable {
        rendered: true,
        aria_hidden: false,
    };
    rig.page
        .set_ring(&[("settings-close-btn", shown), ("reset-settings-btn", shown)]);
}

// `test_settings_panel_stays_open_while_an_ime_composes_r1042` (one case for each mark): Escape
// cancels the composition and Tab moves among the candidates, even on the last control. The log of
// the Python test stays empty: no hide, no cancelled key, no focus move.
#[test]
fn every_mark_of_an_input_method_key_leaves_escape_and_tab_to_the_input_method() {
    for (mark, is_composing, key_code) in IME_MARKS {
        let rig = Rig::booted();
        two_controls(&rig);
        rig.open();
        rig.page.focus_on(Some("reset-settings-btn"));
        let before = rig.page.log().len();
        for name in ["Escape", "Tab"] {
            assert!(
                !rig.page.press(&marked(name, is_composing, key_code)),
                "{mark}: {name} is not cancelled"
            );
        }
        assert!(rig.page.panel_open(), "{mark}: the panel stays open");
        assert_eq!(rig.page.log().len(), before, "{mark}: nothing happened");
        assert_eq!(
            rig.page.active().as_deref(),
            Some("reset-settings-btn"),
            "{mark}: the focus stays on the last control"
        );
    }
}

// `test_settings_panel_closes_and_traps_for_ordinary_keys_r1042`: with no mark, Escape closes, a
// letter does nothing and Tab on the last control wraps to the first and is cancelled. The old
// handler stays attached when its `hideSettings` is a stub, so the Python log has all three
// steps. Here the dialog stops listening when it closes, so the steps need two openings.
#[test]
fn ordinary_keys_close_and_trap_the_panel() {
    let rig = Rig::booted();
    two_controls(&rig);
    rig.open();
    assert!(!rig.page.press(&marked("Escape", false, 27)));
    assert!(!rig.page.panel_open());

    rig.open();
    rig.page.focus_on(Some("reset-settings-btn"));
    let before = rig.page.log().len();
    assert!(!rig.page.press(&marked("a", false, 65)));
    assert_eq!(rig.page.log().len(), before, "a letter is not the dialog's");
    assert!(
        rig.page.press(&marked("Tab", false, 9)),
        "the wrap is cancelled"
    );
    assert_eq!(rig.page.active().as_deref(), Some("settings-close-btn"));
}

// `test_settings_panel_closes_on_the_next_escape_once_the_composition_is_over_r1042`: a marked
// Escape and a marked Tab are left alone, and the next plain Escape and plain Tab work.
#[test]
fn the_next_plain_keys_work_once_the_composition_is_over() {
    let rig = Rig::booted();
    two_controls(&rig);
    rig.open();
    rig.page.focus_on(Some("reset-settings-btn"));
    assert!(!rig.page.press(&marked("Escape", true, 229)));
    assert!(rig.page.panel_open());
    assert!(!rig.page.press(&marked("Tab", true, 229)));
    assert_eq!(rig.page.active().as_deref(), Some("reset-settings-btn"));
    assert!(rig.page.press(&marked("Tab", false, 9)));
    assert_eq!(rig.page.active().as_deref(), Some("settings-close-btn"));
    assert!(!rig.page.press(&marked("Escape", false, 27)));
    assert!(!rig.page.panel_open());
}

#[test]
fn tab_wraps_from_the_last_control_to_the_first_and_back() {
    let rig = Rig::booted();
    let shown = Focusable {
        rendered: true,
        aria_hidden: false,
    };
    let hidden = Focusable {
        rendered: false,
        aria_hidden: false,
    };
    rig.page.set_ring(&[
        ("settings-close-btn", shown),
        ("sound-mute", shown),
        ("bark-url", hidden),
        ("reset-settings-btn", shown),
    ]);
    rig.open();
    rig.page.focus_on(Some("reset-settings-btn"));
    assert!(rig.page.press_key("Tab"));
    assert_eq!(rig.page.active().as_deref(), Some("settings-close-btn"));
    let mut back = key("Tab");
    back.shift = true;
    assert!(rig.page.press(&back));
    assert_eq!(rig.page.active().as_deref(), Some("reset-settings-btn"));
    // In the middle the browser moves the focus.
    rig.page.focus_on(Some("sound-mute"));
    assert!(!rig.page.press_key("Tab"));
    assert_eq!(rig.page.active().as_deref(), Some("sound-mute"));
    // Other keys are not the business of the trap.
    assert!(!rig.page.press_key("a"));
}

#[test]
fn a_click_on_the_backdrop_hides_the_dialog_twice_as_the_two_listeners_do() {
    let rig = Rig::booted();
    rig.page.focus_on(Some("settings-btn"));
    rig.open();
    rig.page.click("settings-panel");
    let log = rig.page.log();
    assert_eq!(log.iter().filter(|line| *line == "hide_panel").count(), 2);
    // The second hide has no note of the focus and goes to the gear button.
    assert_eq!(
        log.iter()
            .filter(|line| line.starts_with("restore_focus"))
            .count(),
        2
    );
    assert_eq!(rig.page.active().as_deref(), Some("settings-btn"));
}

#[test]
fn a_click_inside_the_dialog_does_not_hide_it() {
    let rig = Rig::booted();
    rig.open();
    rig.page.click("test-notification-btn");
    rig.handles.settle();
    assert!(rig.page.panel_open());
    rig.page.click_inside("settings-panel", "sound-mute");
    assert!(rig.page.panel_open());
}

#[test]
fn the_close_button_hides_and_puts_the_device_key_back_to_hidden() {
    let rig = Rig::booted();
    rig.open();
    rig.page.click("bark-device-key-toggle");
    rig.page.click("settings-close-btn");
    assert!(!rig.page.panel_open());
    assert_eq!(
        rig.page.attr_of("bark-device-key", "type").as_deref(),
        Some("password")
    );
}

#[test]
fn the_focus_goes_to_the_gear_when_the_noted_element_is_gone() {
    let rig = Rig::booted();
    rig.page.add("temporary");
    rig.page.focus_on(Some("temporary"));
    rig.open();
    rig.page.remove("temporary");
    rig.page.click("settings-close-btn");
    assert_eq!(rig.page.active().as_deref(), Some("settings-btn"));
}

#[test]
fn a_first_open_before_init_waits_for_init_then_opens() {
    let rig = Rig::new();
    rig.handles.http.hold(NOTIFY_GET);
    rig.spawn(rig.manager.init());
    rig.manager.show_settings();
    rig.handles.settle();
    assert!(!rig.page.panel_open());
    rig.handles.http.release(NOTIFY_GET);
    rig.handles.settle();
    assert!(rig.page.panel_open());
    // It reads again after opening, as every open does.
    assert_eq!(rig.handles.http.count(NOTIFY_GET), 2);
    assert_eq!(rig.handles.http.count(FEEDBACK_GET), 2);
}

// --- test buttons

#[test]
fn the_test_notification_says_sent_when_something_was_delivered() {
    let rig = Rig::booted();
    rig.open();
    rig.page.click("test-notification-btn");
    rig.handles.settle();
    assert_eq!(rig.notify.calls.all(), ["send_test"]);
    assert_eq!(
        rig.last_status(),
        Some(("status.testNotifySent".to_owned(), StatusKind::Success))
    );
}

#[test]
fn the_test_notification_says_why_nothing_was_shown() {
    let rig = Rig::booted();
    *rig.notify.test_answer.borrow_mut() = Ok(TestOutcome {
        ok: false,
        hint: Some("Allow notifications for this site".to_owned()),
    });
    rig.page.click("test-notification-btn");
    rig.handles.settle();
    assert_eq!(
        rig.last_status(),
        Some((
            "Allow notifications for this site".to_owned(),
            StatusKind::Error
        ))
    );
    *rig.notify.test_answer.borrow_mut() = Ok(TestOutcome {
        ok: false,
        hint: None,
    });
    rig.page.click("test-notification-btn");
    rig.handles.settle();
    assert_eq!(
        rig.last_status(),
        Some(("status.testNotifyNotShown".to_owned(), StatusKind::Error))
    );
}

#[test]
fn the_test_notification_reports_an_error_that_was_thrown() {
    let rig = Rig::booted();
    *rig.notify.test_answer.borrow_mut() = Err("no permission".to_owned());
    rig.page.click("test-notification-btn");
    rig.handles.settle();
    assert_eq!(
        rig.last_status(),
        Some((
            "status.testNotifyFailed: no permission".to_owned(),
            StatusKind::Error
        ))
    );
    assert_eq!(
        rig.page.errors(),
        ["Test notification failed: no permission"]
    );
}

#[test]
fn the_bark_test_asks_for_the_switch_and_the_key_before_it_sends() {
    let rig = Rig::booted();
    rig.page.click("test-bark-notification-btn");
    rig.handles.settle();
    assert_eq!(
        rig.last_status(),
        Some(("status.enableBarkFirst".to_owned(), StatusKind::Warning))
    );
    rig.page.toggle("bark-notification-enabled", true);
    rig.handles.settle();
    rig.page.click("test-bark-notification-btn");
    rig.handles.settle();
    assert_eq!(
        rig.last_status(),
        Some(("status.configureBark".to_owned(), StatusKind::Warning))
    );
    assert!(rig.posts(BARK_TEST).is_empty());
}

/// A rig with Bark on and a Device Key, ready for the test button.
fn bark_rig() -> Rig {
    let rig = Rig::booted();
    rig.page.toggle("bark-notification-enabled", true);
    rig.page.edit("bark-device-key", "devkey");
    rig.handles.settle();
    rig
}

#[test]
fn the_bark_test_sends_the_settings_and_shows_the_message_of_the_server() {
    let rig = bark_rig();
    rig.page.click("test-bark-notification-btn");
    rig.handles.settle();
    let statuses = rig.statuses();
    assert_eq!(
        statuses[statuses.len() - 2..],
        [
            ("status.sendingBark".to_owned(), StatusKind::Info),
            ("Sent".to_owned(), StatusKind::Success)
        ]
    );
    let body = &rig.posts(BARK_TEST)[0];
    assert_eq!(body["bark_device_key"], json!("devkey"));
    assert_eq!(body["bark_url"], json!("https://api.day.app/push"));
}

#[test]
fn the_bark_test_shows_a_refusal_and_a_failure_to_reach_the_server() {
    let rig = bark_rig();
    rig.handles
        .http
        .answer(BARK_TEST, 400, r#"{"status":"error","message":"bad key"}"#);
    rig.page.click("test-bark-notification-btn");
    rig.handles.settle();
    assert_eq!(
        rig.last_status(),
        Some(("bad key".to_owned(), StatusKind::Error))
    );
    rig.handles.http.answer(BARK_TEST, 500, "{}");
    rig.page.click("test-bark-notification-btn");
    rig.handles.settle();
    assert_eq!(
        rig.last_status(),
        Some(("status.barkFailed".to_owned(), StatusKind::Error))
    );
    rig.handles
        .http
        .fail(BARK_TEST, network(BARK_TEST, "Failed to fetch"));
    rig.page.click("test-bark-notification-btn");
    rig.handles.settle();
    assert_eq!(
        rig.last_status(),
        Some(("status.barkTestFailed".to_owned(), StatusKind::Error))
    );
    // Each refusal prints the answer, and a call that threw prints its error, as `console.error`.
    let errors = rig.page.errors();
    assert_eq!(errors.len(), 3);
    assert!(errors[0].starts_with("Bark notification send failed: {"));
    assert!(errors[0].contains("bad key"));
    assert_eq!(errors[1], "Bark notification send failed: {}");
    assert_eq!(errors[2], "Bark test notification failed: Failed to fetch");
}

#[test]
fn the_bark_test_request_goes_out_in_the_click() {
    let rig = bark_rig();
    rig.handles.http.hold(BARK_TEST);
    rig.page.click("test-bark-notification-btn");
    // No settle: the request was sent from inside the click.
    assert_eq!(rig.handles.http.count(BARK_TEST), 1);
}

// --- reset

#[test]
fn a_refused_reset_changes_nothing() {
    let rig = Rig::booted();
    rig.page.toggle("sound-mute", true);
    rig.handles.settle();
    let posts = rig.posts(NOTIFY_SET).len();
    rig.page.set_confirm(false);
    rig.page.click("reset-settings-btn");
    rig.handles.settle();
    assert_eq!(rig.page.confirms(), [RESET_CONFIRM]);
    assert!(rig.settings().sound_mute);
    assert_eq!(rig.posts(NOTIFY_SET).len(), posts);
}

#[test]
fn a_reset_keeps_the_bark_url_and_key_clears_the_sound_and_saves_and_sends() {
    let rig = Rig::new();
    rig.handles.http.answer(
        NOTIFY_GET,
        200,
        &server_config(json!({
            "sound_mute": true,
            "bark_enabled": true,
            "bark_device_key": "keep-me",
            "bark_url": "https://push.example/x"
        })),
    );
    *rig.notify.sound.borrow_mut() = Some(CustomSoundMeta {
        name: "ding.mp3".to_owned(),
        size: 2048.0,
    });
    rig.manager.boot();
    rig.handles.settle();
    rig.page.click("reset-settings-btn");
    rig.handles.settle();
    let settings = rig.settings();
    assert!(!settings.sound_mute);
    assert!(!settings.bark_enabled);
    assert_eq!(settings.bark_device_key, "keep-me");
    assert_eq!(settings.bark_url, "https://push.example/x");
    assert!(
        rig.notify
            .calls
            .all()
            .contains(&"clear_custom_sound".to_owned())
    );
    assert_eq!(rig.page.value_of("bark-device-key"), "keep-me");
    assert!(rig.page.hidden_of("bark-settings-fields"));
    let posts = rig.posts(NOTIFY_SET);
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0]["barkDeviceKey"], json!("keep-me"));
    assert_eq!(posts[0]["soundMute"], json!(false));
    assert_eq!(
        rig.page
            .attr_of("custom-sound-status", "data-status")
            .as_deref(),
        Some("empty")
    );
}

// --- the custom sound

fn sound_file(name: &str) -> PickedFile {
    PickedFile {
        name: name.to_owned(),
        size: 3000.0,
        mime: "audio/mpeg".to_owned(),
        file: None,
    }
}

#[test]
fn the_custom_sound_shows_what_the_browser_keeps() {
    let rig = Rig::new();
    *rig.notify.sound.borrow_mut() = Some(CustomSoundMeta {
        name: "ding.mp3".to_owned(),
        size: 2560.0,
    });
    rig.manager.boot();
    rig.handles.settle();
    assert_eq!(rig.page.text_of("custom-sound-status"), "ding.mp3 (3 KB)");
    assert_eq!(
        rig.page
            .attr_of("custom-sound-status", "data-status")
            .as_deref(),
        Some("uploaded")
    );
    assert_eq!(rig.page.attr_of("custom-sound-status", "data-i18n"), None);
    assert!(!rig.page.disabled_of("custom-sound-test"));
    assert!(!rig.page.disabled_of("custom-sound-clear"));
}

#[test]
fn with_no_sound_the_status_says_so_and_the_buttons_are_off() {
    let rig = Rig::booted();
    assert_eq!(
        rig.page.text_of("custom-sound-status"),
        "settings.customSound.notUploaded"
    );
    assert_eq!(
        rig.page
            .attr_of("custom-sound-status", "data-i18n")
            .as_deref(),
        Some("settings.customSound.notUploaded")
    );
    assert!(rig.page.disabled_of("custom-sound-test"));
    assert!(rig.page.disabled_of("custom-sound-clear"));
}

#[test]
fn a_chosen_sound_is_saved_shown_and_played_and_the_file_box_is_emptied() {
    let rig = Rig::booted();
    rig.page
        .set_value("custom-sound-input", "C:\\fakepath\\ding.mp3");
    rig.page
        .pick_file("custom-sound-input", Some(sound_file("ding.mp3")));
    rig.handles.settle();
    assert_eq!(
        rig.notify.calls.all(),
        ["save_custom_sound ding.mp3", "play_custom_sound"]
    );
    assert_eq!(rig.page.text_of("custom-sound-status"), "ding.mp3 (3 KB)");
    assert_eq!(rig.page.value_of("custom-sound-input"), "");
}

#[test]
fn a_refused_sound_shows_the_message_of_its_code() {
    let rig = Rig::booted();
    for (code, message) in [
        ("invalid_mime", "settings.customSound.errors.invalidMime"),
        ("too_large", "settings.customSound.errors.tooLarge"),
        ("read_failed", "settings.customSound.errors.readFailed"),
        (
            "storage_failed",
            "settings.customSound.errors.storageFailed",
        ),
        ("decode_failed", "settings.customSound.errors.decodeFailed"),
        (
            "duration_too_long",
            "settings.customSound.errors.durationTooLong",
        ),
        ("something else", "settings.customSound.errors.generic"),
        ("", "settings.customSound.errors.generic"),
    ] {
        *rig.notify.save_answer.borrow_mut() = Ok(SoundSave::Failed(code.to_owned()));
        rig.page
            .pick_file("custom-sound-input", Some(sound_file("x.bin")));
        rig.handles.settle();
        assert_eq!(rig.page.text_of("custom-sound-status"), message, "{code}");
        assert_eq!(
            rig.page
                .attr_of("custom-sound-status", "data-i18n")
                .as_deref(),
            Some(message)
        );
        assert_eq!(
            rig.page
                .attr_of("custom-sound-status", "data-status")
                .as_deref(),
            Some("error")
        );
    }
    *rig.notify.save_answer.borrow_mut() = Err("boom".to_owned());
    rig.page
        .pick_file("custom-sound-input", Some(sound_file("x.bin")));
    rig.handles.settle();
    assert_eq!(
        rig.page.text_of("custom-sound-status"),
        "settings.customSound.errors.generic"
    );
}

// `test_custom_sound_upload_resets_file_input_when_save_rejects_r452` and `..._when_save_throws_r452`.
// A rejected promise and a thrown error are one case here: the seam gives `Err` for both. The
// change handler does not let the error out, saves once, says the generic message and empties the
// file box so that the same file can be picked again.
#[test]
fn a_save_that_fails_still_empties_the_file_box_and_says_generic() {
    let rig = Rig::booted();
    *rig.notify.save_answer.borrow_mut() = Err("boom".to_owned());
    rig.page
        .set_value("custom-sound-input", "/fake/path/bad.wav");
    rig.page.pick_file(
        "custom-sound-input",
        Some(PickedFile {
            name: "bad.wav".to_owned(),
            size: 128.0,
            mime: "audio/wav".to_owned(),
            file: None,
        }),
    );
    rig.handles.settle();
    assert_eq!(rig.notify.calls.all(), ["save_custom_sound bad.wav"]);
    assert_eq!(rig.page.value_of("custom-sound-input"), "");
    assert_eq!(
        rig.page.text_of("custom-sound-status"),
        "settings.customSound.errors.generic"
    );
    assert_eq!(
        rig.page
            .attr_of("custom-sound-status", "data-status")
            .as_deref(),
        Some("error")
    );
    assert!(
        rig.page.errors().is_empty(),
        "nothing is logged as an error"
    );
}

#[test]
fn an_emptied_file_box_only_resets_itself() {
    let rig = Rig::booted();
    rig.page.set_value("custom-sound-input", "x");
    rig.page.pick_file("custom-sound-input", None);
    rig.handles.settle();
    assert_eq!(rig.page.value_of("custom-sound-input"), "");
    assert!(rig.notify.calls.all().is_empty());
}

#[test]
fn the_sound_buttons_play_and_clear() {
    let rig = Rig::booted();
    *rig.notify.sound.borrow_mut() = Some(CustomSoundMeta {
        name: "a.mp3".to_owned(),
        size: 1024.0,
    });
    rig.page.click("custom-sound-test");
    rig.handles.settle();
    rig.page.click("custom-sound-clear");
    assert_eq!(
        rig.notify.calls.all(),
        ["play_custom_sound", "clear_custom_sound"]
    );
    assert!(rig.page.disabled_of("custom-sound-test"));
    assert_eq!(
        rig.page
            .attr_of("custom-sound-status", "data-status")
            .as_deref(),
        Some("empty")
    );
}

#[test]
fn the_custom_sound_is_not_wired_unless_all_four_elements_are_there() {
    let rig = Rig::new();
    rig.page.remove("custom-sound-status");
    rig.manager.boot();
    rig.handles.settle();
    assert_eq!(rig.page.text_of("custom-sound-status"), "");
    assert!(!rig.page.disabled_of("custom-sound-test"));
}

// --- the editor button

#[test]
fn the_editor_button_is_enabled_with_a_title_that_names_the_editor() {
    let rig = Rig::booted();
    assert!(!rig.page.disabled_of("open-config-file-btn"));
    assert_eq!(
        rig.page.attr_of("open-config-file-btn", "aria-disabled"),
        None
    );
    assert_eq!(
        rig.page.attr_of("open-config-file-btn", "title").as_deref(),
        Some("Open with Cursor")
    );
}

#[test]
fn the_editor_title_takes_the_translation_and_fills_the_editor() {
    let rig = Rig::new();
    rig.text.texts.borrow_mut().insert(
        "settings.openConfigInIdeReady".to_owned(),
        "Open with {editor} now".to_owned(),
    );
    rig.manager.boot();
    rig.handles.settle();
    assert_eq!(
        rig.page.attr_of("open-config-file-btn", "title").as_deref(),
        Some("Open with Cursor now")
    );
}

#[test]
fn the_editor_button_is_off_with_a_reason_in_each_case_the_old_script_names() {
    for (status, body, reason) in [
        (403, "{}", REMOTE_BLOCKED),
        (500, "{}", NO_EDITOR_AVAILABLE),
        (200, "null", NO_EDITOR_AVAILABLE),
        (200, r#"{"success":false}"#, NO_EDITOR_AVAILABLE),
        (
            200,
            r#"{"success":true,"editor_available":false,"system_fallback_available":false}"#,
            NO_SUPPORTED_EDITOR,
        ),
        (200, "not json", NO_EDITOR_AVAILABLE),
    ] {
        let rig = Rig::new();
        rig.handles.http.answer(INFO, status, body);
        rig.manager.boot();
        rig.handles.settle();
        assert!(
            rig.page.disabled_of("open-config-file-btn"),
            "{status} {body}"
        );
        assert_eq!(
            rig.page
                .attr_of("open-config-file-btn", "aria-disabled")
                .as_deref(),
            Some("true")
        );
        assert_eq!(rig.page.text_of("open-config-file-status"), reason);
        assert_eq!(
            rig.page.attr_of("open-config-file-btn", "title").as_deref(),
            Some(reason)
        );
    }
}

#[test]
fn an_info_request_that_fails_disables_the_button_and_warns() {
    let rig = Rig::new();
    rig.handles.http.fail(INFO, network(INFO, "offline"));
    rig.manager.boot();
    rig.handles.settle();
    assert!(rig.page.disabled_of("open-config-file-btn"));
    assert_eq!(
        rig.page.warnings(),
        ["open-config-file info fetch failed: offline"]
    );
}

#[test]
fn a_system_fallback_alone_enables_the_button_with_the_system_default() {
    let rig = Rig::new();
    rig.handles.http.answer(
        INFO,
        200,
        r#"{"success":true,"editor":"Cursor","editor_available":false,"system_fallback_available":true}"#,
    );
    rig.text.texts.borrow_mut().insert(
        "settings.openConfigInIdeReady".to_owned(),
        "Open with {editor}".to_owned(),
    );
    rig.manager.boot();
    rig.handles.settle();
    assert!(!rig.page.disabled_of("open-config-file-btn"));
    assert_eq!(
        rig.page.attr_of("open-config-file-btn", "title").as_deref(),
        Some("Open with system default")
    );
}

#[test]
fn the_reply_answer_fills_the_box_of_the_config_file() {
    let rig = Rig::new();
    rig.page
        .set_attr("config-file-path", "data-i18n-value", Some("page.loading"));
    rig.handles.http.answer(
        FEEDBACK_GET,
        200,
        &json!({
            "status": "success",
            "config": default_feedback(),
            "meta": { "config_file": "/home/u/.config/aiia/config.toml" }
        })
        .to_string(),
    );
    rig.manager.boot();
    rig.handles.settle();
    assert_eq!(
        rig.page.value_of("config-file-path"),
        "/home/u/.config/aiia/config.toml"
    );
    assert_eq!(
        rig.page.attr_of("config-file-path", "data-i18n-value"),
        None
    );
}

#[test]
fn a_reply_answer_without_a_path_or_a_success_leaves_the_box_alone() {
    for body in [
        json!({ "status": "success", "config": default_feedback() }),
        json!({ "status": "success", "config": default_feedback(), "meta": { "config_file": "" } }),
        json!({ "status": "error", "config": default_feedback(), "meta": { "config_file": "/x" } }),
        json!({ "status": "success", "meta": { "config_file": "/x" } }),
    ] {
        let rig = Rig::new();
        rig.page
            .set_attr("config-file-path", "data-i18n-value", Some("page.loading"));
        rig.handles
            .http
            .answer(FEEDBACK_GET, 200, &body.to_string());
        rig.manager.boot();
        rig.handles.settle();
        assert_eq!(rig.page.value_of("config-file-path"), "");
        assert_eq!(
            rig.page
                .attr_of("config-file-path", "data-i18n-value")
                .as_deref(),
            Some("page.loading"),
            "{body}"
        );
    }
}

#[test]
fn opening_the_file_shows_the_path_and_the_editor_and_restores_the_button() {
    let rig = Rig::booted();
    rig.page
        .set_attr("config-file-path", "data-i18n-value", Some("x"));
    rig.page.click("open-config-file-btn");
    rig.handles.settle();
    assert_eq!(rig.page.value_of("config-file-path"), "/home/u/config.toml");
    assert_eq!(
        rig.page.attr_of("config-file-path", "data-i18n-value"),
        None
    );
    assert_eq!(
        rig.page.text_of("open-config-file-status"),
        "Opened with Cursor."
    );
    assert!(rig.page.has_class("open-config-file-status", "is-success"));
    assert!(!rig.page.disabled_of("open-config-file-btn"));
    assert_eq!(rig.posts(OPEN), [json!({})]);
}

#[test]
fn the_button_is_off_while_the_file_opens_and_comes_back_as_it_was() {
    let rig = Rig::booted();
    rig.handles.http.hold(OPEN);
    rig.page.click("open-config-file-btn");
    rig.handles.settle();
    assert!(rig.page.disabled_of("open-config-file-btn"));
    assert_eq!(rig.page.text_of("open-config-file-status"), OPENING);
    rig.handles.http.release(OPEN);
    rig.handles.settle();
    assert!(!rig.page.disabled_of("open-config-file-btn"));
}

#[test]
fn a_refused_open_shows_the_error_of_the_server_or_the_fallback_text() {
    let rig = Rig::booted();
    rig.handles
        .http
        .answer(OPEN, 400, r#"{"success":false,"error":"no editor"}"#);
    rig.page.click("open-config-file-btn");
    rig.handles.settle();
    assert_eq!(rig.page.text_of("open-config-file-status"), "no editor");
    assert!(rig.page.has_class("open-config-file-status", "is-error"));
    rig.handles.http.answer(OPEN, 500, "<html>");
    rig.page.click("open-config-file-btn");
    rig.handles.settle();
    assert_eq!(rig.page.text_of("open-config-file-status"), OPEN_FAILED);
    rig.handles.http.answer(OPEN, 200, "null");
    rig.page.click("open-config-file-btn");
    rig.handles.settle();
    assert_eq!(rig.page.text_of("open-config-file-status"), OPEN_FAILED);
    assert!(rig.page.has_class("open-config-file-status", "is-error"));
    assert!(!rig.page.has_class("open-config-file-status", "is-success"));
}

#[test]
fn an_open_request_that_fails_shows_the_fallback_text_and_logs_an_error() {
    let rig = Rig::booted();
    rig.handles.http.fail(OPEN, network(OPEN, "offline"));
    rig.page.click("open-config-file-btn");
    rig.handles.settle();
    assert_eq!(rig.page.text_of("open-config-file-status"), OPEN_FAILED);
    assert_eq!(rig.page.errors(), ["Open config file failed: offline"]);
    assert!(!rig.page.disabled_of("open-config-file-btn"));
}

// --- the address of the Bark link

fn loopback_rig() -> Rig {
    let rig = Rig::new();
    rig.handles.http.answer(
        BASE,
        200,
        r#"{"success":true,"is_loopback":true,"effective_base_url":"http://127.0.0.1:8080","suggested_lan_base_url":"http://10.0.0.2:8080","recommendation":"set_external_base_url"}"#,
    );
    rig
}

#[test]
fn the_base_url_check_says_ok_and_hides_the_copy_button() {
    let rig = Rig::booted();
    assert!(!rig.page.hidden_of("bark-base-url-status-item"));
    assert_eq!(
        rig.page.text_of("bark-base-url-status-message"),
        BASE_OK.replace("{url}", "http://192.168.1.5:8080")
    );
    assert_eq!(rig.page.text_of("bark-base-url-status-suggestion"), "");
    assert!(rig.page.has_class("bark-base-url-status-item", "is-ok"));
    assert!(
        !rig.page
            .has_class("bark-base-url-status-item", "is-warning")
    );
    assert!(rig.page.hidden_of("bark-base-url-copy-btn"));
}

#[test]
fn the_base_url_check_warns_about_a_loopback_address_and_offers_the_lan_address() {
    let rig = loopback_rig();
    rig.manager.boot();
    rig.handles.settle();
    assert!(
        rig.page
            .has_class("bark-base-url-status-item", "is-warning")
    );
    assert!(!rig.page.has_class("bark-base-url-status-item", "is-ok"));
    assert_eq!(
        rig.page.text_of("bark-base-url-status-message"),
        BASE_LOOPBACK.replace("{url}", "http://127.0.0.1:8080")
    );
    assert_eq!(
        rig.page.text_of("bark-base-url-status-suggestion"),
        BASE_SUGGEST_LAN
    );
    assert!(!rig.page.hidden_of("bark-base-url-copy-btn"));
    assert_eq!(
        rig.page
            .attr_of("bark-base-url-copy-btn", "data-lan-url")
            .as_deref(),
        Some("http://10.0.0.2:8080")
    );
    assert_eq!(
        rig.page
            .attr_of("bark-base-url-copy-btn", "title")
            .as_deref(),
        Some("http://10.0.0.2:8080")
    );
}

#[test]
fn the_base_url_check_without_a_lan_address_says_so_and_hides_the_copy_button() {
    let rig = Rig::new();
    rig.handles.http.answer(
        BASE,
        200,
        r#"{"success":true,"is_loopback":false,"effective_base_url":"","recommendation":"unreachable"}"#,
    );
    rig.manager.boot();
    rig.handles.settle();
    assert_eq!(
        rig.page.text_of("bark-base-url-status-message"),
        BASE_UNREACHABLE
    );
    assert_eq!(
        rig.page.text_of("bark-base-url-status-suggestion"),
        BASE_SUGGEST_NO_LAN
    );
    assert!(rig.page.hidden_of("bark-base-url-copy-btn"));
    assert_eq!(
        rig.page
            .attr_of("bark-base-url-copy-btn", "data-lan-url")
            .as_deref(),
        Some("")
    );
}

#[test]
fn the_base_url_check_hides_itself_when_it_cannot_say() {
    for (status, body) in [
        (500, "{}"),
        (200, "null"),
        (200, r#"{"success":false}"#),
        (200, "x"),
    ] {
        let rig = Rig::new();
        rig.handles.http.answer(BASE, status, body);
        rig.manager.boot();
        rig.handles.settle();
        assert!(
            rig.page.hidden_of("bark-base-url-status-item"),
            "{status} {body}"
        );
    }
}

#[test]
fn the_recheck_button_asks_again_and_the_copy_button_copies_and_labels_itself() {
    let rig = loopback_rig();
    rig.manager.boot();
    rig.handles.settle();
    rig.page.click("bark-base-url-recheck-btn");
    rig.handles.settle();
    assert_eq!(rig.handles.http.count(BASE), 2);
    rig.page.click("bark-base-url-copy-btn");
    rig.handles.settle();
    assert_eq!(rig.page.copied(), ["http://10.0.0.2:8080"]);
    assert_eq!(
        rig.page.span_of("bark-base-url-copy-btn").as_deref(),
        Some("Copied")
    );
    rig.handles.advance(1499);
    assert_eq!(
        rig.page.span_of("bark-base-url-copy-btn").as_deref(),
        Some("Copied")
    );
    rig.handles.advance(1);
    assert_eq!(
        rig.page.span_of("bark-base-url-copy-btn").as_deref(),
        Some("Copy LAN address")
    );
    rig.page.set_copy_ok(false);
    rig.page.click("bark-base-url-copy-btn");
    rig.handles.settle();
    assert_eq!(
        rig.page.span_of("bark-base-url-copy-btn").as_deref(),
        Some("Copy failed")
    );
}

#[test]
fn a_second_copy_restarts_the_label_timer() {
    let rig = loopback_rig();
    rig.manager.boot();
    rig.handles.settle();
    rig.page.click("bark-base-url-copy-btn");
    rig.handles.settle();
    rig.handles.advance(1000);
    rig.page.click("bark-base-url-copy-btn");
    rig.handles.settle();
    rig.handles.advance(1000);
    assert_eq!(
        rig.page.span_of("bark-base-url-copy-btn").as_deref(),
        Some("Copied")
    );
    rig.handles.advance(500);
    assert_eq!(
        rig.page.span_of("bark-base-url-copy-btn").as_deref(),
        Some("Copy LAN address")
    );
}

// `test_copy_buttons_one_clipboard_path_r810.py`, `TestWebUiLanUrlButton`: the old code put back the
// text that it found on the second click, which was the feedback of the first.
#[test]
fn two_copies_in_a_row_end_on_the_idle_label_whatever_each_result_was() {
    for (first, second) in [(true, true), (true, false), (false, true), (false, false)] {
        let rig = loopback_rig();
        rig.manager.boot();
        rig.handles.settle();
        rig.page.set_copy_ok(first);
        rig.page.click("bark-base-url-copy-btn");
        rig.handles.settle();
        rig.page.set_copy_ok(second);
        rig.page.click("bark-base-url-copy-btn");
        rig.handles.settle();
        let shown = if second { "Copied" } else { "Copy failed" };
        assert_eq!(
            rig.page.span_of("bark-base-url-copy-btn").as_deref(),
            Some(shown),
            "{first} then {second}"
        );
        rig.handles.advance(1500);
        assert_eq!(
            rig.page.span_of("bark-base-url-copy-btn").as_deref(),
            Some("Copy LAN address"),
            "{first} then {second}"
        );
    }
}

#[test]
fn the_copy_label_comes_back_in_the_language_of_the_moment() {
    let rig = loopback_rig();
    rig.manager.boot();
    rig.handles.settle();
    rig.page.click("bark-base-url-copy-btn");
    rig.handles.settle();
    rig.text.texts.borrow_mut().insert(
        "settings.baseUrlCopyLan".to_owned(),
        "Copiar URL de LAN".to_owned(),
    );
    rig.handles.advance(1500);
    assert_eq!(
        rig.page.span_of("bark-base-url-copy-btn").as_deref(),
        Some("Copiar URL de LAN")
    );
}

#[test]
fn the_copy_button_with_no_address_copies_nothing() {
    let rig = Rig::booted();
    rig.page.click("bark-base-url-copy-btn");
    rig.handles.settle();
    assert!(rig.page.copied().is_empty());
}

// --- the reply settings

fn type_prompt(rig: &Rig, text: &str) {
    rig.page.type_into("feedback-resubmit-prompt", text);
}

#[test]
fn typing_in_the_reply_boxes_is_saved_after_a_quiet_moment_as_one_request() {
    let rig = Rig::booted();
    type_prompt(&rig, "a");
    rig.handles.advance(500);
    type_prompt(&rig, "ab");
    rig.page.type_into("feedback-prompt-suffix", "tail");
    rig.handles.advance(FEEDBACK_DEBOUNCE_MS - 1);
    assert!(rig.posts(FEEDBACK_SET).is_empty());
    rig.handles.advance(1);
    assert_eq!(
        rig.posts(FEEDBACK_SET),
        [json!({ "resubmit_prompt": "ab", "prompt_suffix": "tail" })]
    );
    assert_eq!(
        rig.last_status(),
        Some((
            "settings.feedbackConfigSaved".to_owned(),
            StatusKind::Success
        ))
    );
    assert_eq!(rig.manager.feedback_config().resubmit_prompt, "ab");
    assert_eq!(rig.echo.borrow().len(), 1);
}

#[test]
fn the_countdown_is_saved_as_the_server_keeps_it_and_a_bad_text_goes_back() {
    let rig = Rig::booted();
    rig.page.edit("feedback-countdown", "5");
    assert_eq!(rig.page.value_of("feedback-countdown"), "10");
    rig.handles.advance(FEEDBACK_DEBOUNCE_MS);
    assert_eq!(
        rig.posts(FEEDBACK_SET),
        [json!({ "frontend_countdown": 10 })]
    );
    rig.page.edit("feedback-countdown", "soon");
    assert_eq!(rig.page.value_of("feedback-countdown"), "10");
    rig.handles.advance(FEEDBACK_DEBOUNCE_MS);
    assert_eq!(rig.posts(FEEDBACK_SET).len(), 1);
    rig.page.edit("feedback-countdown", "0");
    rig.handles.advance(FEEDBACK_DEBOUNCE_MS);
    assert_eq!(
        rig.posts(FEEDBACK_SET)[1],
        json!({ "frontend_countdown": 0 })
    );
    rig.page.edit("feedback-countdown", " 90 ");
    assert_eq!(rig.page.value_of("feedback-countdown"), "90");
}

#[test]
fn the_mode_box_is_saved() {
    let rig = Rig::booted();
    rig.page.edit("feedback-resubmit-mode", "rotate");
    rig.handles.advance(FEEDBACK_DEBOUNCE_MS);
    assert_eq!(
        rig.posts(FEEDBACK_SET),
        [json!({ "resubmit_mode": "rotate" })]
    );
}

#[test]
fn a_refused_reply_save_shows_the_message_of_the_server_and_keeps_the_old_value() {
    let rig = Rig::booted();
    rig.handles.http.answer(
        FEEDBACK_SET,
        400,
        r#"{"status":"error","message":"too long"}"#,
    );
    type_prompt(&rig, "x");
    rig.handles.advance(FEEDBACK_DEBOUNCE_MS);
    assert_eq!(
        rig.last_status(),
        Some(("too long".to_owned(), StatusKind::Error))
    );
    assert_eq!(rig.manager.feedback_config().resubmit_prompt, "Keep going");
}

#[test]
fn a_reply_save_that_could_not_be_written_says_so() {
    let rig = Rig::booted();
    rig.handles.http.answer(
        FEEDBACK_SET,
        200,
        r#"{"status":"success","persisted":false}"#,
    );
    type_prompt(&rig, "x");
    rig.handles.advance(FEEDBACK_DEBOUNCE_MS);
    assert_eq!(
        rig.last_status(),
        Some(("settings.configNotPersisted".to_owned(), StatusKind::Error))
    );
}

#[test]
fn a_reply_save_that_does_not_reach_the_server_logs_an_error_and_says_so() {
    let rig = Rig::booted();
    rig.handles
        .http
        .fail(FEEDBACK_SET, network(FEEDBACK_SET, "offline"));
    type_prompt(&rig, "x");
    rig.handles.advance(FEEDBACK_DEBOUNCE_MS);
    assert_eq!(rig.page.errors(), ["Save feedback config failed: offline"]);
    assert_eq!(
        rig.last_status(),
        Some((
            "settings.feedbackConfigSaveFailed".to_owned(),
            StatusKind::Error
        ))
    );
}

#[test]
fn reply_edits_during_a_save_are_merged_into_one_follow_up_request() {
    let rig = Rig::booted();
    rig.handles.http.hold(FEEDBACK_SET);
    type_prompt(&rig, "one");
    rig.handles.advance(FEEDBACK_DEBOUNCE_MS);
    type_prompt(&rig, "two");
    rig.handles.advance(FEEDBACK_DEBOUNCE_MS);
    rig.page.type_into("feedback-prompt-suffix", "three");
    rig.handles.advance(FEEDBACK_DEBOUNCE_MS);
    assert_eq!(rig.posts(FEEDBACK_SET).len(), 1);
    rig.handles.http.release(FEEDBACK_SET);
    rig.handles.settle();
    let posts = rig.posts(FEEDBACK_SET);
    assert_eq!(posts.len(), 2);
    assert_eq!(posts[0], json!({ "resubmit_prompt": "one" }));
    assert_eq!(
        posts[1],
        json!({ "resubmit_prompt": "two", "prompt_suffix": "three" })
    );
    assert_eq!(rig.manager.feedback_config().prompt_suffix, "three");
    // One line for the run.
    assert_eq!(rig.statuses().len(), 1);
}

#[test]
fn the_lists_are_drawn_from_the_server_and_numbered() {
    let rig = Rig::booted();
    rig.open();
    assert_eq!(
        rig.page.rows_of(PromptKind::Followups),
        vec![vec!["next".to_owned()], vec!["after".to_owned()]]
    );
    assert_eq!(
        rig.page.rows_of(PromptKind::Presets),
        vec![vec!["first".to_owned(), "One".to_owned(), "s1".to_owned()]]
    );
    let sync = rig
        .page
        .sync_of(PromptKind::Followups, 0)
        .expect("the first row was synced");
    assert_eq!(sync.title, "settings.followupRound");
    assert!(sync.up_at_edge);
    assert!(!sync.down_at_edge);
    assert_eq!(
        rig.page.text_of("resubmit-followups-count"),
        "settings.promptListCount"
    );
    assert!(rig.page.hidden_of("resubmit-followups-empty"));
    assert_eq!(rig.page.text_of("resubmit-followups-badge"), "2");
    assert!(!rig.page.hidden_of("resubmit-followups-badge"));
}

#[test]
fn the_fillers_of_a_message_reach_the_page_filled() {
    let rig = Rig::booted();
    {
        let mut texts = rig.text.texts.borrow_mut();
        for (key, text) in [
            ("settings.followupRound", "Auto-reply {{number}}"),
            ("settings.promptListCount", "{{count}} of {{max}}"),
            ("env.secureOrigin", "Yes ({{origin}})"),
        ] {
            texts.insert(key.to_owned(), text.to_owned());
        }
    }
    rig.page
        .set_secure(Some(true))
        .set_origin("http://host:8080");
    rig.open();
    // The first sentence is round 2, so the second row is round 3.
    let sync = rig
        .page
        .sync_of(PromptKind::Followups, 1)
        .expect("the second row was synced");
    assert_eq!(sync.title, "Auto-reply 3");
    assert_eq!(rig.page.text_of("resubmit-followups-count"), "2 of 20");
    assert!(
        rig.page
            .html_of("notification-secure-context-status")
            .ends_with("Yes (http://host:8080)")
    );
}

#[test]
fn the_bark_test_shows_the_message_of_response_json_when_the_answer_is_no_json() {
    // The old script read the answer with `response.json()`, and Chrome words its error with a
    // prefix that `JSON.parse` does not have. The toast shows that message.
    let rig = bark_rig();
    rig.text.texts.borrow_mut().insert(
        "status.barkTestFailed".to_owned(),
        "Test push failed: {{reason}}".to_owned(),
    );
    rig.handles
        .http
        .answer(BARK_TEST, 502, "<html>bad gateway</html>");
    rig.page.click("test-bark-notification-btn");
    rig.handles.settle();
    let wanted = "Failed to execute 'json' on 'Response': Unexpected token in JSON: <html>bad gateway</html>";
    assert_eq!(
        rig.last_status(),
        Some((format!("Test push failed: {wanted}"), StatusKind::Error))
    );
    assert_eq!(
        rig.page.errors(),
        [format!("Bark test notification failed: {wanted}")]
    );
}

#[test]
fn a_filler_in_a_line_of_the_status_toast_is_filled_too() {
    let rig = bark_rig();
    rig.text.texts.borrow_mut().insert(
        "status.barkTestFailed".to_owned(),
        "Test push failed: {{reason}}".to_owned(),
    );
    rig.handles
        .http
        .fail(BARK_TEST, network(BARK_TEST, "Failed to fetch"));
    rig.page.click("test-bark-notification-btn");
    rig.handles.settle();
    assert_eq!(
        rig.last_status(),
        Some((
            "Test push failed: Failed to fetch".to_owned(),
            StatusKind::Error
        ))
    );
}

#[test]
fn adding_a_row_adds_an_empty_row_saves_nothing_and_focuses_its_first_box() {
    let rig = Rig::booted();
    rig.open();
    rig.page.click("resubmit-followups-add");
    assert_eq!(rig.page.rows_of(PromptKind::Followups).len(), 3);
    assert_eq!(
        rig.page.focus_log(PromptKind::Followups),
        [Focus::FirstBox(2)]
    );
    rig.handles.advance(FEEDBACK_DEBOUNCE_MS * 2);
    assert!(rig.posts(FEEDBACK_SET).is_empty());
    assert_eq!(rig.page.text_of("resubmit-followups-badge"), "3");
}

#[test]
fn the_add_button_stops_at_the_limit() {
    let rig = Rig::booted();
    rig.open();
    let max = PromptKind::Followups.max();
    for _ in 0..max + 10 {
        rig.page.click("resubmit-followups-add");
    }
    assert_eq!(rig.page.rows_of(PromptKind::Followups).len(), max);
    assert!(rig.page.disabled_of("resubmit-followups-add"));
}

#[test]
fn typing_in_a_row_saves_the_whole_list_with_blank_rows_dropped() {
    let rig = Rig::booted();
    rig.open();
    rig.page.click("resubmit-followups-add");
    rig.page
        .type_row(PromptKind::Followups, 0, BoxField::Text, "changed");
    rig.handles.advance(FEEDBACK_DEBOUNCE_MS);
    assert_eq!(
        rig.posts(FEEDBACK_SET),
        [json!({ "resubmit_followups": ["changed", "after"] })]
    );
}

#[test]
fn a_row_moves_up_and_down_and_the_new_order_is_saved_and_the_button_is_focused_again() {
    let rig = Rig::booted();
    rig.open();
    rig.page.press_row(PromptKind::Followups, 1, RowAction::Up);
    assert_eq!(
        rig.page.rows_of(PromptKind::Followups),
        vec![vec!["after".to_owned()], vec!["next".to_owned()]]
    );
    assert_eq!(
        rig.page.focus_log(PromptKind::Followups),
        [Focus::Button {
            row: 0,
            action: RowAction::Up
        }]
    );
    rig.handles.advance(FEEDBACK_DEBOUNCE_MS);
    assert_eq!(
        rig.posts(FEEDBACK_SET),
        [json!({ "resubmit_followups": ["after", "next"] })]
    );
    rig.page
        .press_row(PromptKind::Followups, 0, RowAction::Down);
    assert_eq!(
        rig.page.rows_of(PromptKind::Followups),
        vec![vec!["next".to_owned()], vec!["after".to_owned()]]
    );
}

#[test]
fn a_move_at_the_end_of_the_list_does_nothing() {
    let rig = Rig::booted();
    rig.open();
    rig.page.press_row(PromptKind::Followups, 0, RowAction::Up);
    rig.page
        .press_row(PromptKind::Followups, 1, RowAction::Down);
    rig.handles.advance(FEEDBACK_DEBOUNCE_MS);
    assert!(rig.posts(FEEDBACK_SET).is_empty());
    assert!(rig.page.focus_log(PromptKind::Followups).is_empty());
}

#[test]
fn removing_a_row_saves_the_rest_and_focuses_a_neighbour_or_the_add_button() {
    let rig = Rig::booted();
    rig.open();
    rig.page
        .press_row(PromptKind::Followups, 0, RowAction::Remove);
    assert_eq!(
        rig.page.rows_of(PromptKind::Followups),
        vec![vec!["after".to_owned()]]
    );
    rig.page
        .press_row(PromptKind::Followups, 0, RowAction::Remove);
    assert!(rig.page.rows_of(PromptKind::Followups).is_empty());
    assert_eq!(
        rig.page.focus_log(PromptKind::Followups),
        [Focus::FirstBox(0), Focus::Add]
    );
    assert!(!rig.page.hidden_of("resubmit-followups-empty"));
    assert!(rig.page.hidden_of("resubmit-followups-badge"));
    rig.handles.advance(FEEDBACK_DEBOUNCE_MS);
    assert_eq!(
        rig.posts(FEEDBACK_SET),
        [json!({ "resubmit_followups": [] })]
    );
}

#[test]
fn leaving_a_phase_box_trims_it_and_saves_the_table() {
    let rig = Rig::booted();
    rig.open();
    rig.page
        .leave_row(PromptKind::Presets, 0, BoxField::Phase, "  later  ");
    assert_eq!(rig.page.rows_of(PromptKind::Presets)[0][0], "later");
    rig.handles.advance(FEEDBACK_DEBOUNCE_MS);
    assert_eq!(
        rig.posts(FEEDBACK_SET),
        [
            json!({ "prompt_suffix_presets": [{ "phase": "later", "label": "One", "suffix": "s1" }] })
        ]
    );
}

#[test]
fn a_list_that_is_not_in_the_page_is_not_read_as_an_empty_list() {
    let rig = Rig::booted();
    rig.open();
    rig.page.set_list_present(PromptKind::Followups, false);
    rig.page
        .type_row(PromptKind::Followups, 0, BoxField::Text, "x");
    rig.handles.advance(FEEDBACK_DEBOUNCE_MS);
    assert!(rig.posts(FEEDBACK_SET).is_empty());
}

// --- reset of the reply settings

#[test]
fn a_refused_reply_reset_changes_nothing() {
    let rig = Rig::booted();
    rig.page.set_confirm(false);
    rig.page.click("reset-feedback-config-btn");
    rig.handles.settle();
    assert_eq!(rig.page.confirms(), [RESET_FEEDBACK_CONFIRM]);
    assert!(rig.posts(FEEDBACK_RESET).is_empty());
}

#[test]
fn a_reply_reset_takes_the_defaults_of_the_server_and_redraws() {
    let rig = Rig::booted();
    rig.open();
    rig.page.click("reset-feedback-config-btn");
    rig.handles.settle();
    assert_eq!(rig.manager.feedback_config().resubmit_prompt, "");
    assert_eq!(rig.page.value_of("feedback-resubmit-prompt"), "");
    assert!(rig.page.rows_of(PromptKind::Followups).is_empty());
    assert_eq!(
        rig.last_status(),
        Some((
            "settings.feedbackConfigReset".to_owned(),
            StatusKind::Success
        ))
    );
    assert_eq!(rig.echo.borrow().len(), 1);
}

#[test]
fn a_reply_reset_without_defaults_reads_the_settings_again() {
    let rig = Rig::booted();
    rig.handles
        .http
        .answer(FEEDBACK_RESET, 200, r#"{"status":"success"}"#);
    rig.handles.http.answer(
        FEEDBACK_GET,
        200,
        &feedback_config(&json!({ "resubmit_prompt": "from the server" })),
    );
    rig.page.click("reset-feedback-config-btn");
    rig.handles.settle();
    assert_eq!(
        rig.manager.feedback_config().resubmit_prompt,
        "from the server"
    );
    assert_eq!(
        rig.page.value_of("feedback-resubmit-prompt"),
        "from the server"
    );
}

#[test]
fn a_failed_reply_reset_says_why_and_changes_nothing() {
    let rig = Rig::booted();
    rig.handles.http.answer(
        FEEDBACK_RESET,
        500,
        r#"{"status":"error","message":"locked"}"#,
    );
    rig.page.click("reset-feedback-config-btn");
    rig.handles.settle();
    assert_eq!(
        rig.last_status(),
        Some(("locked".to_owned(), StatusKind::Error))
    );
    assert_eq!(rig.manager.feedback_config().resubmit_prompt, "Keep going");
    rig.handles
        .http
        .fail(FEEDBACK_RESET, network(FEEDBACK_RESET, "offline"));
    rig.page.click("reset-feedback-config-btn");
    rig.handles.settle();
    assert_eq!(
        rig.last_status(),
        Some((
            "settings.feedbackConfigResetFailed".to_owned(),
            StatusKind::Error
        ))
    );
}

#[test]
fn a_null_answer_to_a_reply_reset_is_an_error_that_names_the_property() {
    let rig = Rig::booted();
    rig.handles.http.answer(FEEDBACK_RESET, 200, "null");
    rig.page.click("reset-feedback-config-btn");
    rig.handles.settle();
    rig.handles.http.answer(FEEDBACK_RESET, 500, "null");
    rig.page.click("reset-feedback-config-btn");
    rig.handles.settle();
    assert_eq!(
        rig.page.errors(),
        [
            "Reset feedback config failed: Cannot read properties of null (reading 'status')",
            "Reset feedback config failed: Cannot read properties of null (reading 'message')"
        ]
    );
    // The line on screen is the plain failure, and the settings stay as they were.
    assert_eq!(
        rig.last_status(),
        Some((
            "settings.feedbackConfigResetFailed".to_owned(),
            StatusKind::Error
        ))
    );
    assert_eq!(rig.manager.feedback_config().resubmit_prompt, "Keep going");
}

#[test]
fn a_null_answer_for_the_reply_settings_warns_and_gives_the_defaults() {
    let rig = Rig::new();
    rig.handles.http.answer(FEEDBACK_GET, 200, "null");
    rig.manager.boot();
    rig.handles.settle();
    assert_eq!(rig.manager.feedback_config().resubmit_prompt, "");
    assert_eq!(rig.manager.feedback_config().frontend_countdown, 240.0);
    assert_eq!(
        rig.page.warnings(),
        ["Load feedback config failed: Cannot read properties of null (reading 'status')"]
    );
}

#[test]
fn a_reset_drops_the_save_that_is_waiting_and_waits_for_the_one_on_its_way() {
    let rig = Rig::booted();
    rig.open();
    // One save is on its way, and a second waits in the debounce.
    rig.handles.http.hold(FEEDBACK_SET);
    type_prompt(&rig, "old");
    rig.handles.advance(FEEDBACK_DEBOUNCE_MS);
    type_prompt(&rig, "newer");
    rig.page.click("reset-feedback-config-btn");
    rig.handles.settle();
    // The reset waits for the save on its way.
    assert!(rig.posts(FEEDBACK_RESET).is_empty());
    rig.handles.http.release(FEEDBACK_SET);
    rig.handles.settle();
    assert_eq!(rig.posts(FEEDBACK_RESET).len(), 1);
    // The debounced save never goes out, and the late answer neither writes "old" back nor says
    // "saved": the only line is the one of the reset.
    rig.handles.advance(FEEDBACK_DEBOUNCE_MS * 2);
    assert_eq!(
        rig.posts(FEEDBACK_SET),
        [json!({ "resubmit_prompt": "old" })]
    );
    assert_eq!(rig.manager.feedback_config().resubmit_prompt, "");
    assert_eq!(
        rig.statuses(),
        [(
            "settings.feedbackConfigReset".to_owned(),
            StatusKind::Success
        )]
    );
    // The words that waited at the time of the reset are gone. The next edit sends its own key
    // alone, without the stale "newer" next to it.
    rig.page.type_into("feedback-prompt-suffix", "tail");
    rig.handles.advance(FEEDBACK_DEBOUNCE_MS);
    assert_eq!(
        rig.posts(FEEDBACK_SET),
        [
            json!({ "resubmit_prompt": "old" }),
            json!({ "prompt_suffix": "tail" })
        ]
    );
}

#[test]
fn the_waits_are_those_of_the_old_script() {
    assert_eq!(ECHO_WINDOW_MS, 5000);
    assert_eq!(FEEDBACK_DEBOUNCE_MS, 800);
    // The echo helper takes 5000 when it gets no number, and no caller of it passes one.
    assert!(OLD_SCRIPT.contains("typeof ms === \"number\" ? ms : 5000"));
    assert!(!OLD_SCRIPT.contains("_suppressConfigChangedEchoIfAvailable(5"));
    assert!(OLD_SCRIPT.contains("}, 800);"));
    // The focus delay and the label delay of the copy button, which the tests above spell out.
    assert!(OLD_SCRIPT.contains("}, 50);"));
    assert!(OLD_SCRIPT.contains("}, 1500);"));
}

// --- language

fn switch(rig: &Rig, value: &str) {
    rig.manager.after_language_switch(&SwitchEvent {
        value: value.to_owned(),
        lang: Lang::En,
    });
}

#[test]
fn a_language_switch_keeps_the_preference_on_the_page_and_sends_it_with_the_echo_suppressed() {
    let rig = Rig::booted();
    switch(&rig, "zh-CN");
    rig.handles.settle();
    assert_eq!(rig.page.config_lang().as_deref(), Some("zh-CN"));
    assert_eq!(rig.posts(LANGUAGE), [json!({ "language": "zh-CN" })]);
    assert_eq!(rig.echo.borrow().len(), 1);
    assert!(rig.statuses().is_empty());
}

#[test]
fn a_run_of_switches_sends_the_first_and_then_only_the_newest() {
    let rig = Rig::booted();
    rig.handles.http.hold(LANGUAGE);
    switch(&rig, "zh-CN");
    switch(&rig, "en");
    switch(&rig, "auto");
    rig.handles.settle();
    assert_eq!(rig.posts(LANGUAGE).len(), 1);
    rig.handles.http.release(LANGUAGE);
    rig.handles.settle();
    assert_eq!(
        rig.posts(LANGUAGE),
        [
            json!({ "language": "zh-CN" }),
            json!({ "language": "auto" })
        ]
    );
}

#[test]
fn a_language_that_the_server_could_not_write_is_said_once() {
    let rig = Rig::booted();
    rig.handles
        .http
        .answer(LANGUAGE, 200, r#"{"status":"success","persisted":false}"#);
    switch(&rig, "en");
    rig.handles.settle();
    assert_eq!(
        rig.statuses(),
        [("settings.configNotPersisted".to_owned(), StatusKind::Error)]
    );
}

#[test]
fn a_language_save_that_fails_says_nothing_and_warns() {
    let rig = Rig::booted();
    rig.handles.http.answer(LANGUAGE, 500, "{}");
    switch(&rig, "en");
    rig.handles.settle();
    assert!(rig.statuses().is_empty());
    assert_eq!(
        rig.page.warnings(),
        ["Persist language preference failed: 500"]
    );
}

#[test]
fn the_language_box_shows_the_saved_preference_and_falls_back_when_it_is_not_offered() {
    let rig = Rig::booted();
    rig.page.set_config_lang("zh-CN");
    rig.manager.update_ui();
    assert_eq!(rig.page.value_of("language-select"), "zh-CN");
    // `xx` is not offered, so the box shows the language on screen, which is `en`.
    rig.page.set_config_lang("xx");
    rig.manager.update_ui();
    assert_eq!(rig.page.value_of("language-select"), "en");
    // With no `en` either, it shows `auto`.
    rig.page.set_options("language-select", &["auto", "zh-CN"]);
    rig.manager.update_ui();
    assert_eq!(rig.page.value_of("language-select"), "auto");
}

#[test]
fn a_language_change_event_draws_again_what_the_script_builds() {
    let rig = Rig::booted();
    rig.open();
    let infos = rig.handles.http.count(INFO);
    let bases = rig.handles.http.count(BASE);
    rig.page.set_html(
        "browser-support-status",
        &TrustedHtml::new("Detecting".to_owned()),
    );
    rig.text.texts.borrow_mut().insert(
        "settings.followupRound".to_owned(),
        "Round {number}".to_owned(),
    );
    rig.page.lang_changed();
    rig.handles.settle();
    assert_eq!(rig.handles.http.count(INFO), infos + 1);
    assert_eq!(rig.handles.http.count(BASE), bases + 1);
    assert!(
        rig.page
            .html_of("browser-support-status")
            .ends_with("env.supported")
    );
    assert_eq!(
        rig.page
            .sync_of(PromptKind::Followups, 1)
            .map(|sync| sync.title),
        Some("Round {number}".to_owned())
    );
}

#[test]
fn the_permission_event_redraws_the_status_rows() {
    let rig = Rig::booted();
    rig.notify.permission.set(Permission::Granted);
    rig.page.permission_changed();
    assert!(
        rig.page
            .html_of("notification-permission-status")
            .ends_with("env.permGranted")
    );
}

#[test]
fn the_status_rows_follow_the_page_and_the_notification_manager() {
    let rig = Rig::booted();
    rig.manager.update_status();
    assert!(
        rig.page
            .html_of("audio-status")
            .ends_with("env.audioUnavailable")
    );
    assert!(
        rig.page
            .html_of("notification-permission-status")
            .ends_with("env.permNotRequested")
    );
    rig.page.set_secure(Some(false));
    *rig.notify.audio.borrow_mut() = Some("suspended".to_owned());
    rig.manager.update_status();
    assert!(
        rig.page
            .html_of("browser-support-status")
            .ends_with("env.supportedLimited")
    );
    assert!(
        rig.page
            .html_of("notification-permission-status")
            .ends_with("env.permLimited")
    );
    assert!(
        rig.page
            .html_of("audio-status")
            .ends_with("env.audioPaused")
    );
    assert!(
        rig.page
            .html_of("notification-secure-context-status")
            .ends_with("env.insecureOrigin")
    );
    rig.notify.supported.set(false);
    rig.manager.update_status();
    assert!(
        rig.page
            .html_of("browser-support-status")
            .ends_with("env.notSupported")
    );
}
