//! The `auto_resubmit` flag of the submit route, against the answers of the Flask app.
//!
//! `tools/golden/vectors/gap_page_c_submit.py` plays the 25 cases of section D of
//! `tests/test_prompt_switching_r1099.py` on `WebFeedbackUI` and records, after each request,
//! the status, the body and the result that the queue stored. The router must mark a result
//! with `auto_resubmit: true` for the same flags and the same answers, and for no others.

mod tasks_write_support;

#[tokio::test]
async fn the_submit_route_marks_a_countdown_answer_as_the_flask_app_does() {
    tasks_write_support::replay("gap_page_c_submit").await;
}
