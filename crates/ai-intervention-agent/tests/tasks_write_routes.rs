//! The write routes against the Flask app, in process.
//!
//! The three recorders `tasks_write_routes.py`, `tasks_write_feedback.py` and
//! `tasks_write_fuzz.py` play scripts on `WebFeedbackUI`. `tasks_write_support` plays the same
//! scripts on the router of the crate and compares the status, the headers, the body, the tasks,
//! the active task and the single-task page after each request.

mod tasks_write_support;

#[tokio::test]
async fn the_task_routes_answer_like_the_flask_app() {
    tasks_write_support::replay("tasks_write_routes").await;
}

#[tokio::test]
async fn the_feedback_routes_answer_like_the_flask_app() {
    tasks_write_support::replay("tasks_write_feedback").await;
}

#[tokio::test]
async fn random_bodies_get_the_answers_of_the_flask_app() {
    tasks_write_support::replay("tasks_write_fuzz").await;
}
