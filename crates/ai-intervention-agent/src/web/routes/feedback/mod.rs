//! The routes of the single-task page and of the general submit: `POST /api/submit`,
//! `POST /api/update` and `GET /api/feedback`.
//!
//! `web::single_task` holds the state that they read and write, and `web::answers` holds what
//! they share with the submit route of a task.

mod get;
mod submit;
mod update;

use axum::Router;

use crate::web::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(submit::PATH, submit::route())
        .route(update::PATH, update::route())
        .route(get::PATH, get::route())
}
