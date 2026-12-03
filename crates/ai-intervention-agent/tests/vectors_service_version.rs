//! Replays `contract/vectors/service_version.json`: the version rules of the service manager.
//!
//! The release of a version text, the comparison with the version of this process, and the note
//! that says an older Web UI stays. The recorder runs the Python functions with the version of the
//! package fixed, so a replay can use any version for this process.

use std::sync::{Arc, Mutex, PoisonError};

use ai_intervention_agent::service::version::{
    DEFAULT_KEPT, HealthNotes, REPLACE_BUSY, REPLACE_EXIT_WAIT_SECONDS, REPLACE_OFF,
    UNKNOWN_VERSIONS, is_older_than, release_numbers,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};

/// The logger of `service_manager.py` as the logging layer names it.
const LOGGER: &str = "ai_intervention_agent::service_manager";

type Lines = Arc<Mutex<Vec<Value>>>;

struct Capture(Lines);

#[derive(Default)]
struct Message(String);

impl Visit for Message {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.0 = format!("{value:?}");
        }
    }
}

impl<S: Subscriber> Layer<S> for Capture {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        if event.metadata().target() != LOGGER {
            return;
        }
        let level = match *event.metadata().level() {
            Level::ERROR => "error",
            Level::WARN => "warning",
            Level::INFO => "info",
            Level::DEBUG => "debug",
            Level::TRACE => "trace",
        };
        let mut message = Message::default();
        event.record(&mut message);
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(json!([level, message.0]));
    }
}

#[test]
fn the_constants_are_the_ones_of_python() {
    let data = vectors::load("service_version").expect("load vectors");
    let want = &data["constants"];
    let mut unknown: Vec<&str> = UNKNOWN_VERSIONS.to_vec();
    unknown.sort_unstable();
    assert_eq!(want["unknown_versions"], json!(unknown));
    assert_eq!(
        want["replace_exit_wait_seconds"].as_f64(),
        Some(REPLACE_EXIT_WAIT_SECONDS)
    );
    assert_eq!(want["replace_busy"], REPLACE_BUSY);
    assert_eq!(want["replace_off"], REPLACE_OFF);
    assert_eq!(want["default_kept"], DEFAULT_KEPT);
}

#[test]
fn release_numbers_match_python() {
    let data = vectors::load("service_version").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["release"].as_array().expect("cases") {
        let got = match release_numbers(&case["in"]) {
            Ok(release) => json!({"out": release.map(|r| r.parts().to_vec())}),
            Err(_) => json!({"error": "ValueError"}),
        };
        let want = match case.get("error") {
            Some(error) => json!({"error": error}),
            None => json!({"out": case["out"]}),
        };
        replay.check("release numbers", &case["in"], &got, &want);
    }
    replay.finish("service_version release");
}

#[test]
fn the_comparison_with_this_process_matches_python() {
    let data = vectors::load("service_version").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["older"].as_array().expect("cases") {
        let ours = case["ours"].as_str().expect("ours");
        let got = match is_older_than(ours, &case["theirs"]) {
            Ok(older) => json!({"out": older}),
            Err(_) => json!({"error": "ValueError"}),
        };
        let want = match case.get("error") {
            Some(error) => json!({"error": error}),
            None => json!({"out": case["out"]}),
        };
        replay.check(
            "older than this process",
            &json!([ours, case["theirs"]]),
            &got,
            &want,
        );
    }
    replay.finish("service_version older");
}

#[test]
fn the_notes_about_another_version_match_python() {
    let data = vectors::load("service_version").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["notes"].as_array().expect("cases") {
        let ours = case["ours"].as_str().expect("ours");
        let notes = HealthNotes::new();
        let lines: Lines = Arc::default();
        let subscriber = tracing_subscriber::registry().with(Capture(Arc::clone(&lines)));
        tracing::subscriber::with_default(subscriber, || {
            for call in case["calls"].as_array().expect("calls") {
                notes.warn_if_other_version(
                    call["host"].as_str().expect("host"),
                    call["port"].as_i64().expect("port"),
                    ours,
                    &call["theirs"],
                    call["kept"].as_str().unwrap_or(DEFAULT_KEPT),
                );
            }
        });
        let got = Value::Array(lines.lock().unwrap_or_else(PoisonError::into_inner).clone());
        replay.check("version notes", &case["calls"], &got, &case["lines"]);
    }
    replay.finish("service_version notes");
}
