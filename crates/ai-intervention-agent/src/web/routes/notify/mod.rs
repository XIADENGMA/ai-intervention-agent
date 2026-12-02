//! The routes of the notification group. This part reads and writes the settings: the
//! notification settings, and the prompts and the countdown of the feedback loop.
//!
//! `web::notify_settings` holds the rules that turn a body into a change. A module here reads
//! the section, asks the rules, carries the plan out and answers.

mod config_get;
mod config_update;
mod feedback_config;
mod feedback_prompts;
mod reply;

use axum::Router;

use crate::web::state::AppState;

/// The five routes of the settings.
pub fn settings_router() -> Router<AppState> {
    Router::new()
        .route(config_update::PATH, config_update::route())
        .route(config_get::PATH, config_get::route())
        .route(feedback_prompts::PATH, feedback_prompts::route())
        .route(
            feedback_config::UPDATE_PATH,
            feedback_config::update_route(),
        )
        .route(feedback_config::RESET_PATH, feedback_config::reset_route())
}
