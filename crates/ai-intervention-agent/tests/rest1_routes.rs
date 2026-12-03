//! The two answer routes with the requests of the tests for the first answer, the accepted answer
//! and the places in the queue.
//!
//! `tools/golden/vectors/rest1_routes.py` plays the requests of the Python tests on
//! `WebFeedbackUI`. `submit_support` plays the same scripts on the router of the crate and
//! compares the status, the headers, the body, the tasks, the status changes of the queue, the
//! active task and the single-task page after each request.
//!
//! Locks the route cases of `tests/test_first_answer_wins_r851.py`
//! (`TestBothRoutesKeepTheFirstAnswer`), of `tests/test_submit_answer_must_be_accepted_r846.py`
//! and of `tests/test_answered_tasks_take_no_place_r1009.py` (`TestThroughTheRoutes`).

mod submit_support;

use ai_intervention_agent::i18n::get_locale_message;
use aiia_contract::vectors::{self, Replay};
use serde_json::json;

const ALREADY_ANSWERED: &str = "feedback.alreadyAnswered";

#[tokio::test]
async fn the_routes_answer_the_requests_of_the_python_tests_like_the_flask_app() {
    submit_support::replay("rest1_routes").await;
}

/// `test_the_three_languages_say_it_in_their_own_words`: the refusal has a text of its own in each
/// language, and it is not the key.
#[test]
fn the_three_languages_say_it_in_their_own_words() {
    let data = vectors::load("rest1_routes").expect("load vectors");
    let wanted = data["constants"]["alreadyAnswered"]
        .as_object()
        .expect("the texts of the refusal");
    let mut replay = Replay::new();
    let mut texts = Vec::new();
    for (language, want) in wanted {
        let got = get_locale_message(ALREADY_ANSWERED, language, &[]);
        replay.check("text", &json!(language), &json!(got), want);
        assert_ne!(got, ALREADY_ANSWERED, "{language} has no text of its own");
        texts.push(got);
    }
    replay.finish("rest1_routes constants");
    assert_eq!(texts.len(), 3, "the three languages of the test");
    texts.sort();
    texts.dedup();
    assert_eq!(texts.len(), 3, "each language says it in other words");
}
