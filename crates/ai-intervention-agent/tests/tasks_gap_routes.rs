//! The task routes with the requests of the Python tests.
//!
//! `tools/golden/vectors/tasks_gap_routes.py` plays the requests of the tests for the typing
//! extension, the task ids, the loop fields, the header label, the options, the placeholder
//! warning, the explicit timeout and the extension route on `WebFeedbackUI`. `tasks_write_support`
//! plays the same scenarios on the router of the crate and compares the status, the headers, the
//! body, the tasks, the active task and the single-task page after each request.
//!
//! Locks the route cases of `tests/test_typing_extension_keeps_the_task_alive_r883.py`
//! (`TestRoute`), `tests/test_task_ids_the_pages_can_address_r1006.py`,
//! `tests/test_feat_loop_engineering_p1.py::TestHttpApiPassthrough`,
//! `tests/test_loop_context_carries_over_r803.py`, `tests/test_feat_mining3_header_chip.py`,
//! `tests/test_http_task_options_match_the_mcp_path_r930.py`,
//! `tests/test_predefined_options_dual_path_parity_cr10_f3.py`,
//! `tests/test_feat_cr36_placeholder_truncated_warning.py`,
//! `tests/test_task_timeout_explicit_guard_r702.py::TestRouteMarksExplicitTimeout` and
//! `tests/test_feat_countdown_extend.py`.

mod tasks_write_support;

#[tokio::test]
async fn the_routes_answer_the_requests_of_the_python_tests_like_the_flask_app() {
    tasks_write_support::replay("tasks_gap_routes").await;
}
