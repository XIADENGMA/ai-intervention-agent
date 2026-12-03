//! Replays `contract/vectors/gap_notify_title.json`, recorded from the tables of
//! `tests/test_push_title_language_r830.py` by `tools/golden/vectors/gap_notify_title.py`.
//!
//! The recorder reads the `parametrize` marks of the Python tests, so each row here is a row of
//! the Python tests. Each test names the Python test classes that it locks. A test compares the
//! result of Rust with the result that Python gave, and the recorder has already asserted that
//! this result is the one the Python test expects.
//!
//! Differences that are on purpose:
//!
//! - Rust cannot ask Windows for the display language of the user (decision `pages`, row
//!   `The Windows display language is not read`). The `win32` branch of the detection always
//!   falls through to the variables. The table of language ids is replayed against
//!   `lang_from_windows_langid`, and the fall-back rows against the detection, so each half of
//!   the Python path has a lock. The three Python tests that ask the Windows call itself have no
//!   Rust twin: two patch `ctypes`, and one asks the private function for its answer off Windows.
//! - The launcher `launch_feedback_ui` is not ported (`api/mcp-notifier.md`). Its tests run the
//!   function that both paths share, `new_request_title_with`, on the same rows.
//! - Four tests scan the Python source for a title in one language, and two tests import the
//!   package to see what it loads. They test no behavior of the port.

mod gap_notify_support;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ai_intervention_agent::i18n::{
    DEFAULT_LANG, SUPPORTED_LANGS, catalog_lookup, detect_system_lang, detect_system_lang_with,
    get_locale_message, lang_from_windows_langid, resolve_lang_with,
};
use ai_intervention_agent::mcp::notifier::{NewTask, new_request_title_with, new_task_request};
use ai_intervention_agent::mcp::settings::WebUiSettings;
use ai_intervention_agent::notify::models::{NotificationTrigger, NotificationType};
use aiia_contract::fake_bark::FakeBark;
use aiia_contract::vectors::{self, Replay};
use gap_notify_support::Rig;
use serde_json::{Value, json};

const PREFERENCES: [&str; 3] = ["Library", "Preferences", ".GlobalPreferences.plist"];

fn data() -> Value {
    vectors::load("gap_notify_title").expect("load the vectors")
}

fn list<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

/// The environment of a case: a variable that the case does not set is not there.
fn variable<'a>(environ: &'a Value) -> impl Fn(&str) -> Option<String> + 'a {
    move |name| environ.get(name).and_then(Value::as_str).map(str::to_owned)
}

/// A language that the page speaks, as a `'static` name: what `detect_system_lang` answers.
fn language(name: &Value) -> Option<&'static str> {
    let wanted = name.as_str()?;
    SUPPORTED_LANGS
        .iter()
        .copied()
        .find(|known| *known == wanted)
}

fn answer(value: Option<&str>) -> Value {
    value.map_or(Value::Null, Value::from)
}

fn unhex(text: &str) -> Vec<u8> {
    assert_eq!(text.len() % 2, 0, "an even number of hex digits");
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).expect("a hex byte"))
        .collect()
}

fn is_cjk(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(c, '\u{3400}'..='\u{9fff}' | '\u{ff00}'..='\u{ffef}' | '\u{3000}'..='\u{303f}')
    })
}

// A. The language of the system.

/// `TestSystemLanguageFromPosixVariables`: both tables, 22 rows that pick a language and 9 that
/// must not guess.
#[test]
fn the_variables_of_a_posix_system_give_the_language_or_nothing() {
    let data = data();
    let mut replay = Replay::new();
    for case in list(&data, "posix") {
        let var = variable(&case["environ"]);
        let got = detect_system_lang_with("linux", &var, Some(Path::new("/nonexistent-r830")));
        replay.check("posix", &case["environ"], &answer(got), &case["out"]);
    }
    replay.finish("gap_notify_title posix");
}

/// The home directory of a macOS case, built as the Python test builds it. `None` is a machine
/// with no home directory.
struct Home {
    dir: tempfile::TempDir,
    present: bool,
}

fn home_of(case: &Value) -> Home {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path: PathBuf = PREFERENCES
        .iter()
        .fold(dir.path().to_path_buf(), |p, part| p.join(part));
    let mut present = true;
    match &case["home"] {
        Value::Object(file) => {
            fs::create_dir_all(path.parent().expect("a folder")).expect("make the folder");
            fs::write(&path, unhex(file["file"].as_str().expect("hex"))).expect("write the file");
        }
        Value::String(kind) if kind == "directory" => {
            fs::create_dir_all(&path).expect("a directory in the place of the file");
        }
        Value::String(kind) if kind == "missing" => {}
        Value::String(kind) if kind == "none" => present = false,
        other => panic!("an unknown home {other}"),
    }
    Home { dir, present }
}

/// `TestSystemLanguageOnMacOS` and the two tests of the Windows class that look at other systems
/// (`test_the_call_is_not_made_elsewhere`): the property list of the user, a list that cannot be
/// used, a file that is no property list, a directory in its place, no home directory, and a
/// file that only macOS reads.
#[test]
fn the_display_language_of_a_mac_comes_from_its_preferences() {
    let data = data();
    let mut replay = Replay::new();
    for case in list(&data, "macos") {
        let home = home_of(case);
        let var = variable(&case["environ"]);
        let platform = case["platform"].as_str().expect("a platform");
        let got = detect_system_lang_with(platform, &var, home.present.then(|| home.dir.path()));
        replay.check("macos", case, &answer(got), &case["out"]);
    }
    replay.finish("gap_notify_title macos");
}

/// `TestSystemLanguageOnWindows`: the table of language ids and the fall-backs to the variables.
/// The call into Windows is the one thing that Rust does not make, so the id comes from the
/// vector. An id of the table gives its language, and an id that says nothing (or no id) leaves
/// the decision to the variables, which Rust reaches through `win32` with no home.
#[test]
fn a_windows_language_id_maps_and_the_variables_stand_in_when_it_says_nothing() {
    let data = data();
    let mut replay = Replay::new();
    for case in list(&data, "windows") {
        let var = variable(&case["environ"]);
        let mapped = case["langid"].as_i64().and_then(lang_from_windows_langid);
        let got = mapped.or_else(|| detect_system_lang_with("win32", &var, None));
        replay.check("windows", case, &answer(got), &case["out"]);
    }
    replay.finish("gap_notify_title windows");
}

/// `TestTheRealMachine::test_it_answers_with_a_supported_language_or_nothing_and_never_raises`.
#[test]
fn the_real_machine_answers_with_a_supported_language_or_nothing() {
    let got = detect_system_lang();
    assert!(
        got.is_none_or(|lang| SUPPORTED_LANGS.contains(&lang)),
        "{got:?}"
    );
}

// B. The language of the setting.

/// `TestResolveLang`: an explicit language is used and the system is not asked, `auto`, a blank
/// and nothing follow the system, and with no system language English stands in.
#[test]
fn a_setting_or_the_system_decides_the_language() {
    let data = data();
    let mut replay = Replay::new();
    for case in list(&data, "resolve") {
        let configured = case["configured"].as_str();
        let system = language(&case["system"]);
        let mut asked = false;
        let got = resolve_lang_with(configured, || {
            asked = true;
            system
        });
        let got = json!({"asked": asked, "out": got});
        let want = json!({"asked": case["asked"], "out": case["out"]});
        replay.check("resolve", case, &got, &want);
        if configured.is_some_and(|text| ["en", "zh-CN", "zh-TW"].contains(&text)) {
            assert!(!asked, "the system is not asked for {configured:?}");
        }
    }
    replay.finish("gap_notify_title resolve");
}

/// `test_auto_without_a_system_language_is_english`: the default language is English.
#[test]
fn english_is_the_default_language() {
    assert_eq!(DEFAULT_LANG, "en");
    assert_eq!(resolve_lang_with(Some("auto"), || None), "en");
    assert_eq!(resolve_lang_with(Some(""), || None), "en");
    assert_eq!(resolve_lang_with(None, || None), "en");
}

// C. The title of the push.

fn web_ui(language: &str) -> WebUiSettings {
    WebUiSettings {
        host: "127.0.0.1".to_owned(),
        port: 18998,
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

fn channel(kind: NotificationType) -> &'static str {
    match kind {
        NotificationType::Web => "WEB",
        NotificationType::Sound => "SOUND",
        NotificationType::Bark => "BARK",
        NotificationType::System => "SYSTEM",
    }
}

/// `TestTheTitleOfThePushForTheMcpTool`: a chosen language is the language of the title whatever
/// the system says, `auto` follows the system, English stands in when the system does not say,
/// and the rest of the push is what it was (the message, three channels in order, channels
/// without a provider skipped, the source).
#[test]
fn the_push_of_the_mcp_tool_has_the_title_of_the_language() {
    let data = data();
    let mut replay = Replay::new();
    for case in list(&data, "mcp") {
        let settings = web_ui(case["language"].as_str().expect("a language"));
        let task = NewTask {
            task_id: "task-r830",
            message: "hello",
            web_ui: &settings,
        };
        let system = language(&case["system"]);
        let request = new_task_request(&task, false, "", || system);
        assert_eq!(request.trigger, NotificationTrigger::Immediate);
        let types: Vec<&str> = request
            .types
            .as_deref()
            .unwrap_or_default()
            .iter()
            .map(|kind| channel(*kind))
            .collect();
        let got = json!({
            "title": request.title,
            "message": request.message,
            "types": types,
            "skip_unavailable": request.skip_unavailable,
            "source": request.metadata["source"],
        });
        let want = json!({
            "title": case["title"],
            "message": case["message"],
            "types": case["types"],
            "skip_unavailable": case["skip_unavailable"],
            "source": case["source"],
        });
        replay.check("mcp", case, &got, &want);
    }
    replay.finish("gap_notify_title mcp");
}

/// `TestTheTitleOfThePushForTheDeprecatedLauncher`: the launcher and the tool take their title
/// from one function. The launcher is not ported, so the five rows run on that function.
#[test]
fn the_title_of_the_deprecated_launcher_is_the_title_of_the_tool() {
    let data = data();
    let mut replay = Replay::new();
    for case in list(&data, "launcher") {
        let system = language(&case["system"]);
        let got = new_request_title_with(case["language"].as_str().expect("a language"), || system);
        replay.check("launcher", case, &Value::from(got), &case["title"]);
    }
    replay.finish("gap_notify_title launcher");
}

// D. The Test Bark button.

/// `TestTheTestBarkButton::test_the_test_push_is_in_the_language_of_the_page`: the route answers in
/// the language of `Accept-Language`, and the push that reaches the Bark server carries the
/// title and the body of that language and the key.
#[tokio::test]
async fn the_test_push_is_in_the_language_of_the_page() {
    let data = data();
    for case in list(&data, "button") {
        let server = FakeBark::start(Vec::new()).expect("a stand-in Bark server");
        let rig = Rig::in_memory();
        let accept = case["accept_language"].as_str().expect("a header");
        let answer = rig
            .post_with(
                "/api/test-bark",
                &[("accept-language", accept)],
                &json!({
                    "bark_device_key": "KEY123",
                    "bark_url": format!("{}/push", server.base_url()),
                }),
            )
            .await;
        assert_eq!(answer.status, 200, "{accept}: {}", answer.text);
        let seen = server.wait_for(1, Duration::from_secs(10));
        assert_eq!(seen.len(), 1, "{accept}");
        assert_eq!(seen[0].path, "/push", "{accept}");
        let sent: Value = serde_json::from_str(&seen[0].body).expect("a JSON push");
        assert_eq!(sent["title"], case["title"], "{accept}");
        assert_eq!(sent["body"], case["body"], "{accept}");
        assert_eq!(sent["device_key"], case["device_key"], "{accept}");
    }
}

// E. The table of messages.

/// `TestTheMessageTable::test_every_language_has_every_text` and the check that the catalog gives
/// the text that Python gives.
#[test]
fn every_language_has_every_text() {
    let data = data();
    let mut replay = Replay::new();
    for case in list(&data, "messages") {
        let lang = case["language"].as_str().expect("a language");
        let key = case["key"].as_str().expect("a key");
        let stored = catalog_lookup(lang, key);
        assert!(stored.is_some_and(|text| !text.is_empty()), "{lang} {key}");
        let got = json!({"text": stored, "out": get_locale_message(key, lang, &[])});
        let want = json!({"text": case["text"], "out": case["out"]});
        replay.check("messages", case, &got, &want);
    }
    replay.finish("gap_notify_title messages");
    assert_eq!(
        SUPPORTED_LANGS.to_vec(),
        data["constants"]["supported"]
            .as_array()
            .expect("the languages")
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
    );
}

/// `test_the_texts_are_the_ones_that_were_written_into_the_code` and
/// `test_english_is_english_and_traditional_is_not_a_copy_of_simplified`: the constants that the
/// Python test writes by hand are the texts of the catalog, English has no Chinese in it, and
/// each Traditional text differs from the Simplified one.
#[test]
fn the_texts_are_the_ones_the_test_writes_down() {
    let data = data();
    let constants = &data["constants"];
    for (set, key) in [
        ("titles", "notify.newRequestTitle"),
        ("test_titles", "notify.barkTestTitle"),
        ("test_bodies", "notify.barkTestBody"),
    ] {
        for lang in SUPPORTED_LANGS {
            assert_eq!(
                Value::from(get_locale_message(key, lang, &[])),
                constants[set][lang],
                "{set} in {lang}"
            );
        }
    }
    for key in constants["keys"].as_array().expect("the keys") {
        let key = key.as_str().expect("a key");
        let english = catalog_lookup("en", key).expect("an English text");
        assert!(!is_cjk(english), "{key}: {english}");
        assert_ne!(
            catalog_lookup("zh-TW", key),
            catalog_lookup("zh-CN", key),
            "{key}"
        );
    }
}
