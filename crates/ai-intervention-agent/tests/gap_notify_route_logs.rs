//! What the config routes log when the file cannot take the change.
//!
//! Python locks: `TestTheLogTellsTheSameStory` of
//! `test_config_routes_say_when_the_file_cannot_take_the_change_r1065.py`
//! (`test_a_warning_instead_of_the_line_that_says_it_was_written` and
//! `test_control_a_good_file_keeps_the_info_lines`).
//!
//! The Python test reads the Chinese texts of the route logger. The texts here are English, as
//! the other log lines of the port are (`api/webcore.md`), so the assertion is the same story in
//! the words that the Rust routes use: a warning that says "in memory only" for each route
//! instead of the line that says it was saved, and for a good file the lines that say it was.
//!
//! The routes change the config on a blocking thread. A subscriber that is set for the test
//! thread would miss those events, so this binary sets one for the whole process and has a
//! single test.

mod gap_notify_support;

use std::sync::{Arc, Mutex};

use gap_notify_support::Rig;
use serde_json::json;
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};

const NOTIFICATION: &str = "/api/update-notification-config";
const FEEDBACK: &str = "/api/update-feedback-config";
const RESET: &str = "/api/reset-feedback-config";

const VALID: &[u8] = b"[web_ui]\nport = 18792\n\n[notification]\nsound_volume = 80\n";
const BROKEN: &[u8] =
    b"[web_ui]\nport = 18792\nthis is not valid toml\n\n[notification]\nsound_volume = 80\n";

/// The routes log under this module path.
const ROUTES: &str = "ai_intervention_agent::web::routes::notify";

#[derive(Clone, Default)]
struct Lines(Arc<Mutex<Vec<(Level, String)>>>);

struct Capture(Lines);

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
        if !event.metadata().target().starts_with(ROUTES) {
            return;
        }
        let mut message = Message(String::new());
        event.record(&mut message);
        self.0
            .0
            .lock()
            .expect("log lock")
            .push((*event.metadata().level(), message.0));
    }
}

impl Lines {
    fn take(&self) -> Vec<(Level, String)> {
        std::mem::take(&mut *self.0.lock().expect("log lock"))
    }
}

/// Send one change to each of the three routes.
async fn change_everything(rig: &Rig) {
    for answer in [
        rig.post(NOTIFICATION, &json!({"webIcon": "x.png"})).await,
        rig.post(FEEDBACK, &json!({"prompt_suffix": "x"})).await,
        rig.post_empty(RESET).await,
    ] {
        assert_eq!(answer.status, 200, "{}", answer.text);
    }
}

fn about(lines: &[(Level, String)], level: Level, words: &[&str]) -> usize {
    lines
        .iter()
        .filter(|(seen, text)| *seen == level && words.iter().all(|word| text.contains(word)))
        .count()
}

#[tokio::test]
async fn the_log_tells_the_same_story_as_the_answer() {
    let lines = Lines::default();
    let subscriber = tracing_subscriber::registry().with(Capture(lines.clone()));
    tracing::subscriber::set_global_default(subscriber).expect("one subscriber in this binary");

    // A file that cannot be parsed: a warning for each route, and no line that says it was saved.
    let rig = Rig::on_file(BROKEN);
    change_everything(&rig).await;
    let seen = lines.take();
    assert_eq!(
        about(
            &seen,
            Level::WARN,
            &["notification settings", "in memory only"]
        ),
        1,
        "{seen:?}"
    );
    assert_eq!(
        about(&seen, Level::WARN, &["feedback settings", "in memory only"]),
        2,
        "the update and the reset: {seen:?}"
    );
    assert_eq!(
        about(&seen, Level::INFO, &["updated"]) + about(&seen, Level::INFO, &["saved"]),
        0,
        "{seen:?}"
    );
    drop(rig);

    // Control: a good file keeps the info lines and has no warning about memory.
    let rig = Rig::on_file(VALID);
    change_everything(&rig).await;
    let seen = lines.take();
    assert_eq!(
        about(&seen, Level::INFO, &["notification settings", "updated"]),
        1,
        "{seen:?}"
    );
    assert_eq!(
        about(&seen, Level::INFO, &["feedback settings", "saved"]),
        2,
        "the update and the reset: {seen:?}"
    );
    assert_eq!(
        about(&seen, Level::WARN, &["in memory only"]),
        0,
        "{seen:?}"
    );
}
