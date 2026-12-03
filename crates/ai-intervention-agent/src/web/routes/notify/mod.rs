//! The routes of the notification group, in two parts.
//!
//! `sending_router` holds the routes that send a notification: the Bark test of the settings
//! page, the push for new tasks and the self-test of the channels.
//!
//! `settings_router` holds the routes that read and write the settings: the notification
//! settings, and the prompts and the countdown of the feedback loop. `web::notify_settings`
//! holds the rules that turn a body into a change. A module here reads the section, asks the
//! rules, carries the plan out and answers.

pub mod bark_test;
pub mod base_url;
mod config_get;
mod config_update;
mod feedback_config;
mod feedback_prompts;
pub mod helpers;
pub mod new_tasks;
mod reply;
pub mod system_test;

use axum::Router;
use axum::routing::post;

use crate::web::limiter::{Policy, limited};
use crate::web::state::AppState;

/// `POST /api/test-bark`, `POST /api/notify-new-tasks` and `POST /api/system/notifications/test`.
pub fn sending_router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/test-bark",
            limited(post(bark_test::test_bark), Policy::Default),
        )
        .route(
            "/api/notify-new-tasks",
            limited(post(new_tasks::notify_new_tasks), Policy::Default),
        )
        .route(
            "/api/system/notifications/test",
            limited(
                post(system_test::system_notifications_test),
                Policy::Per("6 per minute"),
            ),
        )
}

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
