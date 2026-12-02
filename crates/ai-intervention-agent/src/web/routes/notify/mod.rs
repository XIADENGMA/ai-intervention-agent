//! The routes that send a notification: the Bark test of the settings page, the push for new
//! tasks and the self-test of the channels.

pub mod bark_test;
pub mod base_url;
pub mod helpers;
pub mod new_tasks;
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
