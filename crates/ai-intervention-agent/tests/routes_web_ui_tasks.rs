//! The requests of `tests/test_web_ui_routes.py` for the feedback and task routes, with a real
//! queue.
//!
//! `tools/golden/vectors/routes_web_ui.py` plays each request of the Python tests on
//! `WebFeedbackUI` with nothing patched: no mock queue, no mock validator, no mock clock.
//! `tasks_write_support` plays the same scripts on the router of the crate and compares the
//! status, the headers, the body, the tasks, the active task and the single-task page after each
//! request. A mock call that a test asserts shows here as the state it leaves in the queue.
//!
//! Locks the route cases of `TestSubmitFeedbackJSON`, `TestSubmitFeedbackForm`,
//! `TestSubmitFeedbackMultipart`, `TestSubmitFeedbackJSONParseFail`, `TestUpdateContent`,
//! `TestGetFeedback`, `TestGetTasks` (the list and the sweep of answered tasks),
//! `TestCreateTask`, `TestGetTaskDetail`, `TestActivateTask`, `TestCloseTask`,
//! `TestSubmitTaskFeedback` and `TestSubmitMultipartEdge`. The cases that need a queue or a lock
//! that raises are in `routes_web_ui_failures.rs`.

mod tasks_write_support;

#[tokio::test]
async fn the_routes_answer_the_requests_of_the_python_tests_like_the_flask_app() {
    tasks_write_support::replay("routes_web_ui").await;
}
