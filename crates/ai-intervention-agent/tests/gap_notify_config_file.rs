//! The config routes on a real config file: a file that cannot be parsed, a save that fails, the
//! reset of the feedback settings and the callback that carries the countdown to the tasks.
//!
//! Python locks: `test_config_routes_say_when_the_file_cannot_take_the_change_r1065.py`,
//! `test_reset_feedback_config_endpoint.py`, `test_feedback_hot_reload.py` and the route test
//! `test_a_server_side_failure_is_still_a_500` of `test_notification_config_atomic_r790.py`.
//!
//! The Python tests run the Flask client against a real `ConfigManager` on a temporary file, or
//! against a mock of it. A mock that returns a section is a config with that section here, and
//! a mock whose `update_section` raises is a manager whose timer cannot start.

mod gap_notify_support;

use std::io;
use std::sync::Arc;
use std::time::Duration;

use ai_intervention_agent::clock::SystemClock;
use ai_intervention_agent::config::paths::PathContext;
use ai_intervention_agent::config::timers::{Job, TimerHandle, Timers};
use ai_intervention_agent::config::{ConfigHandle, ConfigManager};
use ai_intervention_agent::tasks::NewTask;
use ai_intervention_agent::web::config_persistence::persistence_note;
use ai_intervention_agent::web::single_task::ensure_task_queue_runtime_hooks;
use gap_notify_support::Rig;
use serde_json::{Map, Value, json};

const NOTIFICATION: &str = "/api/update-notification-config";
const FEEDBACK: &str = "/api/update-feedback-config";
const RESET: &str = "/api/reset-feedback-config";
const PROMPTS: &str = "/api/get-feedback-prompts";

const PROMPT_SUFFIX_DEFAULT: &str = "\n请积极调用 interactive_feedback 工具";

const VALID: &[u8] = b"[web_ui]\nport = 18792\n\n[notification]\nsound_volume = 80\n";

/// `BROKEN` of r1065: three ways for a file to be no config, sorted by name as the Python test
/// sorts them.
fn broken() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        (
            "binary-garbage",
            (0..=255_u8).cycle().take(256 * 4).collect(),
        ),
        (
            "line-that-is-no-toml",
            b"[web_ui]\nport = 18792\nthis is not valid toml\n\n[notification]\nsound_volume = 80\n"
                .to_vec(),
        ),
        (
            "same-key-twice",
            b"[web_ui]\nport = 18792\nport = 18793\n".to_vec(),
        ),
    ]
}

const BROKEN_LINE: usize = 1;

/// One of the three routes of the `CHANGES` table of r1065.
struct Change {
    name: &'static str,
    url: &'static str,
    body: Option<Value>,
    section: &'static str,
    key: &'static str,
    /// What the key holds afterwards.
    expected: Value,
    /// What the section holds before the route runs, when the route needs something to replace.
    before: Option<Value>,
}

fn changes() -> Vec<Change> {
    vec![
        Change {
            name: "feedback",
            url: FEEDBACK,
            body: Some(json!({"frontend_countdown": 123, "prompt_suffix": "changed suffix"})),
            section: "feedback",
            key: "prompt_suffix",
            expected: json!("changed suffix"),
            before: None,
        },
        Change {
            name: "feedback-reset",
            url: RESET,
            body: None,
            section: "feedback",
            key: "prompt_suffix",
            expected: json!(PROMPT_SUFFIX_DEFAULT),
            before: Some(json!("something of the person's own")),
        },
        Change {
            name: "notification",
            url: NOTIFICATION,
            body: Some(json!({"soundVolume": 30, "webIcon": "changed.png"})),
            section: "notification",
            key: "web_icon",
            expected: json!("changed.png"),
            before: None,
        },
    ]
}

async fn send(rig: &Rig, url: &str, body: &Option<Value>) -> gap_notify_support::Answer {
    match body {
        Some(body) => rig.post(url, body).await,
        None => rig.post_empty(url).await,
    }
}

/// Put `before` in the section of the manager, as the Python test does before the route runs.
fn put_before(rig: &Rig, change: &Change) {
    if let Some(before) = &change.before {
        let keys = Map::from_iter([(change.key.to_owned(), before.clone())]);
        rig.manager()
            .update_section(change.section, &keys, true)
            .expect("the section takes the key");
        assert_eq!(
            &rig.manager().get_section(change.section)[change.key],
            before
        );
    }
}

// r1065, TestTheFlagIsPublic.

/// `test_a_good_file_is_not_invalid`.
#[tokio::test]
async fn a_good_file_is_not_invalid() {
    let rig = Rig::on_file(VALID);
    assert!(!rig.manager().on_disk_config_invalid());
}

/// `test_a_file_that_cannot_be_parsed_is` (3 cases).
#[tokio::test]
async fn a_file_that_cannot_be_parsed_is_invalid() {
    for (kind, content) in broken() {
        let rig = Rig::on_file(&content);
        assert!(rig.manager().on_disk_config_invalid(), "{kind}");
    }
}

/// `test_fixing_the_file_and_reloading_clears_it`.
#[tokio::test]
async fn fixing_the_file_and_reloading_clears_the_flag() {
    let rig = Rig::on_file(&broken()[BROKEN_LINE].1);
    rig.manager().reload();
    assert!(
        rig.manager().on_disk_config_invalid(),
        "still broken: stays set"
    );
    std::fs::write(rig.file.as_ref().expect("a file"), VALID).expect("fix the file");
    rig.manager().reload();
    assert!(!rig.manager().on_disk_config_invalid());
}

/// `test_a_missing_file_is_created_and_is_not_invalid`.
#[test]
fn a_missing_file_is_created_and_is_not_invalid() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let file = dir.path().join("new").join("config.toml");
    let manager = ConfigManager::open(&file.to_string_lossy());
    assert!(!manager.on_disk_config_invalid());
    manager.shutdown();
}

// r1065, TestTheRoutesSayThatNothingWasWritten.

/// `test_the_answer_carries_persisted_false` (9 cases): the answer says the change was applied
/// and not written, and a save leaves the file as the person wrote it.
#[tokio::test]
async fn the_answer_carries_persisted_false() {
    for change in changes() {
        for (kind, content) in broken() {
            let rig = Rig::on_file(&content);
            let answer = send(&rig, change.url, &change.body).await;
            let what = format!("{} on {kind}", change.name);
            assert_eq!(answer.status, 200, "{what}: {}", answer.text);
            let body = answer.json();
            assert_eq!(body["status"], json!("success"), "{what}");
            assert_eq!(body["persisted"], json!(false), "{what}");
            assert!(
                body["message"]
                    .as_str()
                    .is_some_and(|text| !text.is_empty()),
                "{what}"
            );

            // What a save does now: nothing, and the file is the person's own.
            let path = rig.file.clone().expect("a file");
            let before = std::fs::read(&path).expect("read the file");
            rig.manager().force_save().expect("a save that skips");
            assert_eq!(
                std::fs::read(&path).expect("read the file"),
                before,
                "{what}"
            );
        }
    }
}

/// `test_the_change_is_carried_out_in_the_running_process` (3 cases).
#[tokio::test]
async fn the_change_is_carried_out_in_the_running_process() {
    for change in changes() {
        let rig = Rig::on_file(&broken()[BROKEN_LINE].1);
        put_before(&rig, &change);
        let answer = send(&rig, change.url, &change.body).await;
        assert_eq!(answer.status, 200, "{}: {}", change.name, answer.text);
        assert_eq!(
            rig.manager().get_section(change.section)[change.key],
            change.expected,
            "{}",
            change.name
        );
    }
}

/// `test_control_a_good_file_gets_an_answer_without_the_field_and_the_change` (3 cases): the
/// absence of the field is true, because the change is in the file once the writer has run.
#[tokio::test]
async fn a_good_file_gets_an_answer_without_the_field_and_the_change_is_written() {
    for change in changes() {
        let rig = Rig::on_file(VALID);
        put_before(&rig, &change);
        let answer = send(&rig, change.url, &change.body).await;
        assert_eq!(answer.status, 200, "{}: {}", change.name, answer.text);
        let body = answer.json();
        assert_eq!(body["status"], json!("success"), "{}", change.name);
        assert!(body.get("persisted").is_none(), "{}", change.name);

        rig.manager().force_save().expect("the save");
        let text = std::fs::read_to_string(rig.file.as_ref().expect("a file")).expect("read");
        let written: toml_edit::DocumentMut = text.parse().expect("the file is TOML");
        assert_eq!(
            written[change.section][change.key].as_str(),
            change.expected.as_str(),
            "{}: {text}",
            change.name
        );
    }
}

/// `test_fixing_the_file_takes_the_field_away_again` (3 cases).
#[tokio::test]
async fn fixing_the_file_takes_the_field_away_again() {
    for change in changes() {
        let rig = Rig::on_file(&broken()[BROKEN_LINE].1);
        std::fs::write(rig.file.as_ref().expect("a file"), VALID).expect("fix the file");
        rig.manager().reload();
        let answer = send(&rig, change.url, &change.body).await;
        assert_eq!(answer.status, 200, "{}: {}", change.name, answer.text);
        assert!(answer.json().get("persisted").is_none(), "{}", change.name);
    }
}

// r1065, TestAnAnswerWithoutAChangeHasNothingToSay.

/// `test_no_field_it_knows` (2 cases).
#[tokio::test]
async fn an_answer_without_a_change_has_no_note() {
    for url in [NOTIFICATION, FEEDBACK] {
        let rig = Rig::on_file(&broken()[BROKEN_LINE].1);
        let answer = rig.post(url, &json!({"nothing": 1})).await;
        assert_eq!(answer.status, 200, "{url}: {}", answer.text);
        let body = answer.json();
        assert_eq!(body["status"], json!("success"), "{url}");
        assert!(body.get("persisted").is_none(), "{url}");
    }
}

/// `test_a_value_it_refuses` (2 cases).
#[tokio::test]
async fn a_refusal_has_no_note() {
    for (url, body) in [
        (NOTIFICATION, json!({"enabled": null})),
        (FEEDBACK, json!({"frontend_countdown": "x"})),
    ] {
        let rig = Rig::on_file(&broken()[BROKEN_LINE].1);
        let answer = rig.post(url, &body).await;
        assert_eq!(answer.status, 400, "{url}: {}", answer.text);
        assert!(answer.json().get("persisted").is_none(), "{url}");
    }
}

// r1065, TestOnlyARealTrueCounts.

/// `test_true_is_the_verdict`. The other cases of that class (`test_nothing_else_is` with six
/// values, a manager that does not know the flag, a `MagicMock`) hand the note a duck-typed
/// object. The Rust note takes the handle, whose flag is a `bool`, so there is no such input.
#[tokio::test]
async fn the_note_says_not_persisted_only_when_the_file_is_invalid() {
    let broken_handle = Rig::on_file(&broken()[BROKEN_LINE].1);
    assert_eq!(
        Value::Object(persistence_note(&broken_handle.state.config)),
        json!({"persisted": false})
    );
    let good = Rig::on_file(VALID);
    assert!(persistence_note(&good.state.config).is_empty());
    assert!(persistence_note(&ConfigHandle::default()).is_empty());
}

// r790, TestTheRouteRefusesAValueItCannotUseWithA400.

/// A timer that cannot start, as a config manager whose `update_section` raises `OSError`.
struct DiskFull;

impl Timers for DiskFull {
    fn after(&self, _delay: Duration, _job: Job) -> io::Result<TimerHandle> {
        Err(io::Error::other("disk full"))
    }
}

/// A file that has a feedback setting of its own, so that every route changes something. A
/// section that a change leaves as it is is not saved, and so cannot fail.
const OWN_SUFFIX: &[u8] = b"[feedback]\nprompt_suffix = \"mine\"\n";

fn rig_on_a_full_disk() -> Rig {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let file = dir.path().join("config.toml");
    std::fs::write(&file, OWN_SUFFIX).expect("write the file");
    let manager = ConfigManager::open_in(
        &file.to_string_lossy(),
        &PathContext::process(),
        Arc::new(SystemClock::new()),
        Arc::new(DiskFull),
    );
    Rig::on_manager(manager, file, dir)
}

/// `test_a_server_side_failure_is_still_a_500`: only a value that the caller got wrong is a 400.
#[tokio::test]
async fn a_save_that_fails_is_a_500_on_all_three_routes() {
    for change in changes() {
        let rig = rig_on_a_full_disk();
        let body = match change.name {
            "notification" => Some(json!({"webEnabled": false})),
            _ => change.body.clone(),
        };
        let answer = send(&rig, change.url, &body).await;
        assert_eq!(answer.status, 500, "{}: {}", change.name, answer.text);
        assert_eq!(answer.json()["status"], json!("error"), "{}", change.name);
        let message = answer.json()["message"].clone();
        assert!(
            message.as_str().is_some_and(|text| !text.is_empty()),
            "{}: {message}",
            change.name
        );
    }
}

// test_reset_feedback_config_endpoint.py.

/// The nine keys of the `defaults` of the reset. An answer is written with its keys sorted.
const RESET_KEYS: [&str; 9] = [
    "backend_max_wait",
    "frontend_countdown",
    "local_image_dirs",
    "prompt_suffix",
    "prompt_suffix_presets",
    "resubmit_followups",
    "resubmit_mode",
    "resubmit_prompt",
    "skill_dirs",
];

/// `test_success_returns_server_defaults`.
#[tokio::test]
async fn a_reset_answers_with_the_defaults_of_the_server() {
    let rig = Rig::in_memory();
    rig.set_section(
        "feedback",
        &json!({
            "frontend_countdown": 123,
            "resubmit_prompt": "old user override",
            "prompt_suffix": "\nold suffix",
            "timeout": 600,
        }),
    );
    let answer = rig.post_empty(RESET).await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    let body = answer.json();
    assert_eq!(body["status"], json!("success"));
    let defaults = &body["defaults"];
    assert_eq!(defaults["frontend_countdown"], json!(240));
    assert_eq!(
        defaults["resubmit_prompt"],
        json!("请立即调用 interactive_feedback 工具")
    );
    assert_eq!(defaults["prompt_suffix"], json!(PROMPT_SUFFIX_DEFAULT));
    let names: Vec<&str> = defaults
        .as_object()
        .expect("the defaults")
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(names, RESET_KEYS);
}

/// `test_preserves_unrelated_fields`: the nine keys go back, every other key of the section
/// survives, and what is saved holds both.
#[tokio::test]
async fn a_reset_keeps_the_keys_it_does_not_reset() {
    let rig = Rig::on_file(
        b"[feedback]\nfrontend_countdown = 7\nresubmit_prompt = \"x\"\nprompt_suffix = \"y\"\ntimeout = 600\ncustom_user_knob = \"preserve-me\"\n",
    );
    let answer = rig.post_empty(RESET).await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    let section = rig.manager().get_section("feedback");
    assert_eq!(section["custom_user_knob"], json!("preserve-me"));
    assert_eq!(section["timeout"], json!(600));
    assert_eq!(section["frontend_countdown"], json!(240));
    assert_eq!(
        section["resubmit_prompt"],
        json!("请立即调用 interactive_feedback 工具")
    );
    assert_eq!(section["prompt_suffix"], json!(PROMPT_SUFFIX_DEFAULT));

    rig.manager().force_save().expect("the save");
    let text = std::fs::read_to_string(rig.file.as_ref().expect("a file")).expect("read");
    let written: toml_edit::DocumentMut = text.parse().expect("TOML");
    assert_eq!(
        written["feedback"]["custom_user_knob"].as_str(),
        Some("preserve-me")
    );
    assert_eq!(written["feedback"]["timeout"].as_integer(), Some(600));
}

/// `test_resets_skill_dirs_to_the_auto_default` and `test_resets_local_image_dirs_to_the_auto_default`:
/// the whole section goes back, the lists too, and a second reset starts from the defaults
/// again, which is what Python's fresh list per call guarantees.
#[tokio::test]
async fn a_reset_puts_the_directory_lists_back_to_auto() {
    for (key, mine) in [
        ("skill_dirs", json!(["~/my-skills"])),
        ("local_image_dirs", json!([])),
    ] {
        let rig = Rig::in_memory();
        rig.set_section("feedback", &json!({ key: mine }));
        let answer = rig.post_empty(RESET).await;
        assert_eq!(answer.status, 200, "{key}: {}", answer.text);
        assert_eq!(answer.json()["defaults"][key], json!(["auto"]), "{key}");
        assert_eq!(rig.section("feedback")[key], json!(["auto"]), "{key}");
        let again = rig.post_empty(RESET).await.json();
        assert_eq!(again["defaults"][key], json!(["auto"]), "{key}");
    }
}

/// `test_resets_the_prompt_switching_settings`.
#[tokio::test]
async fn a_reset_clears_the_prompt_switching_settings() {
    let rig = Rig::in_memory();
    rig.set_section(
        "feedback",
        &json!({
            "resubmit_followups": ["second", "third"],
            "resubmit_mode": "rotate",
            "prompt_suffix_presets": [{"phase": "review", "label": "", "suffix": "x"}],
        }),
    );
    let answer = rig.post_empty(RESET).await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    let defaults = answer.json()["defaults"].clone();
    assert_eq!(defaults["resubmit_followups"], json!([]));
    assert_eq!(defaults["resubmit_mode"], json!("escalate"));
    assert_eq!(defaults["prompt_suffix_presets"], json!([]));
    let section = rig.section("feedback");
    assert_eq!(section["resubmit_followups"], json!([]));
    assert_eq!(section["resubmit_mode"], json!("escalate"));
    assert_eq!(section["prompt_suffix_presets"], json!([]));
    let again = rig.post_empty(RESET).await.json();
    assert_eq!(again["defaults"]["resubmit_followups"], json!([]));
    assert_eq!(again["defaults"]["prompt_suffix_presets"], json!([]));
}

/// `test_exception_returns_500`: the answer says error with a text, and the text is no trace.
#[tokio::test]
async fn a_reset_that_cannot_be_saved_is_a_500_with_a_text() {
    let rig = rig_on_a_full_disk();
    let answer = rig.post_empty(RESET).await;
    assert_eq!(answer.status, 500, "{}", answer.text);
    let body = answer.json();
    assert_eq!(body["status"], json!("error"));
    let message = body["message"].as_str().expect("a message");
    assert!(!message.is_empty());
    assert!(
        !message.contains("disk full"),
        "the message leaks the cause: {message}"
    );
}

// test_feedback_hot_reload.py.

/// `test_sync_updates_task_queue_and_single_task_default`: a new countdown reaches the waiting
/// tasks and the question that no caller gave a countdown, and the same countdown again changes
/// nothing.
#[tokio::test]
async fn a_new_countdown_reaches_the_waiting_tasks_and_the_unnamed_question() {
    let rig = Rig::in_memory();
    rig.state
        .tasks
        .add_task(NewTask::new("waiting", "prompt"))
        .expect("the queue has room");
    ensure_task_queue_runtime_hooks(&rig.state);
    assert_eq!(rig.state.single_task.lock().auto_resubmit_timeout, 240);

    rig.set_section("feedback", &json!({"frontend_countdown": 120}));
    assert_eq!(timeout_of(&rig, "waiting"), 120);
    assert_eq!(rig.state.single_task.lock().auto_resubmit_timeout, 120);

    // Something else moved the question. A change of another key keeps the countdown at 120, so
    // the callback runs and stops at once.
    rig.state.single_task.lock().auto_resubmit_timeout = 99;
    rig.set_section("feedback", &json!({"resubmit_prompt": "again"}));
    assert_eq!(rig.state.single_task.lock().auto_resubmit_timeout, 99);
    assert_eq!(timeout_of(&rig, "waiting"), 120);
}

/// `test_sync_does_not_override_single_task_explicit_timeout`.
#[tokio::test]
async fn a_countdown_that_a_caller_named_is_not_overridden_by_the_config() {
    let rig = Rig::in_memory();
    rig.state
        .tasks
        .add_task(NewTask::new("waiting", "prompt"))
        .expect("the queue has room");
    ensure_task_queue_runtime_hooks(&rig.state);
    {
        let mut single = rig.state.single_task.lock();
        single.timeout_explicit = true;
        single.auto_resubmit_timeout = 999;
    }
    rig.set_section("feedback", &json!({"frontend_countdown": 100}));
    assert_eq!(timeout_of(&rig, "waiting"), 100);
    assert_eq!(rig.state.single_task.lock().auto_resubmit_timeout, 999);
}

fn timeout_of(rig: &Rig, task_id: &str) -> i64 {
    rig.state
        .tasks
        .get_task(task_id)
        .map(|task| task.auto_resubmit_timeout)
        .expect("the task is in the queue")
}

/// `test_empty_strings_fallback_to_defaults`: a prompt of blanks and an empty suffix read as the
/// defaults of the server.
#[tokio::test]
async fn blank_prompts_read_as_the_defaults() {
    let rig = Rig::in_memory();
    rig.set_section(
        "feedback",
        &json!({"resubmit_prompt": "   ", "prompt_suffix": ""}),
    );
    let answer = rig.get(PROMPTS).await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    let body = answer.json();
    assert_eq!(body["status"], json!("success"));
    assert_eq!(
        body["config"]["resubmit_prompt"],
        json!("请立即调用 interactive_feedback 工具")
    );
    assert_eq!(
        body["config"]["prompt_suffix"],
        json!(PROMPT_SUFFIX_DEFAULT)
    );
}

/// `test_custom_strings_passthrough`.
#[tokio::test]
async fn custom_prompts_are_handed_on_as_they_are() {
    let rig = Rig::in_memory();
    rig.set_section(
        "feedback",
        &json!({"resubmit_prompt": "请重新调用自定义工具", "prompt_suffix": "\n继续等待用户输入"}),
    );
    let answer = rig.get(PROMPTS).await;
    assert_eq!(answer.status, 200, "{}", answer.text);
    let body = answer.json();
    assert_eq!(body["status"], json!("success"));
    assert_eq!(
        body["config"]["resubmit_prompt"],
        json!("请重新调用自定义工具")
    );
    assert_eq!(body["config"]["prompt_suffix"], json!("\n继续等待用户输入"));
}
