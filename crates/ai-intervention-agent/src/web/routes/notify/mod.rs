//! The routes that send a notification: the Bark test of the settings page, the push for new
//! tasks and the self-test of the channels.

pub mod bark_test;
pub mod base_url;
pub mod helpers;

use axum::Router;
use axum::routing::post;

use crate::web::limiter::{Policy, limited};
use crate::web::state::AppState;

/// `POST /api/test-bark`.
pub fn sending_router() -> Router<AppState> {
    Router::new().route(
        "/api/test-bark",
        limited(post(bark_test::test_bark), Policy::Default),
    )
}
