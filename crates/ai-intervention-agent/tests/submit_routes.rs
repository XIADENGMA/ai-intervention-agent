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

/// The route cases of `tests/test_submit_selected_options_unreadable_r799.py`,
/// `tests/test_cut_option_can_be_ticked_r858.py` and
/// `tests/test_submit_selected_options_validation.py`: a `selected_options` text that cannot be
/// read selects nothing on the legacy route and is a 400 on the task route, an option that the
/// server cut comes back whole, one that nobody stored is dropped, and the shapes of the field
/// are cleaned.
#[tokio::test]
async fn the_routes_read_the_ticked_options_like_the_flask_app() {
    replay("submit_options").await;
}

/// The route cases of `tests/test_user_text_newlines_are_normalized_r1020.py`: the text of an
/// answer reaches the queue with LF line breaks only, on the task route and on the legacy route
/// (a form, a form with a file, a JSON object), and the trimming, the other Unicode separators,
/// the ticks and the picture stay as they were.
#[tokio::test]
async fn the_routes_store_line_breaks_as_lf_like_the_flask_app() {
    replay("submit_lines").await;
}

/// The route cases of
/// `tests/test_the_answer_counter_counts_bytes_against_the_servers_limit_r1037.py`: a text field
/// of exactly 500,000 bytes is taken and one byte more is a 413 that leaves the task open, the
/// limit counts bytes and not characters, and a text with every kind of line break, sized to
/// `limit - 1`, `limit` and `limit + 1` bytes on the wire, is taken twice and refused once.
#[tokio::test]
async fn the_task_route_refuses_the_text_one_byte_over_the_limit_like_the_flask_app() {
    replay("submit_limit").await;
}
