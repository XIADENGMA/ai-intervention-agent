//! Replays the recorded scripts of the submit routes on the router, in process.
//!
//! The scripts come from the tests of `POST /api/tasks/<id>/submit` and `POST /api/submit` that
//! the Python suite keeps. Each vector file below names the Python tests it locks.

mod submit_support;

use submit_support::replay;

/// `tests/test_task_submit_needs_an_answer_r912.py` and
/// `tests/test_files_need_an_image_field_to_count_r1071.py`: which requests are an answer. A body
/// with no answer is refused with `400 invalid_body` on both routes, and the task stays open and
/// nobody is told. A file counts only in a field that starts with `image_`.
#[tokio::test]
async fn the_routes_take_the_requests_that_hold_an_answer_like_the_flask_app() {
    replay("submit_answers").await;
}

/// `tests/test_submit_json_body_r829.py` and the route half of
/// `tests/test_lone_surrogates_r845.py`: a JSON body that cannot be read is a 400 and ends
/// nothing, a text field that is not text names itself, a null means not given, and a lone
/// surrogate in `selected_options` or in a JSON body is stored as U+FFFD.
#[tokio::test]
async fn the_legacy_route_reads_json_bodies_and_lone_surrogates_like_the_flask_app() {
    replay("submit_json").await;
}
