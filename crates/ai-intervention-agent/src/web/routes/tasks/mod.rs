//! The routes that read tasks: the list, the loop ledger, the export, one task and the images of
//! its prompt.
//!
//! `web::task_view` holds the serializer and the helpers. The routes that change tasks belong
//! to another module and sit beside this one in the router.

mod detail;
mod export;
mod image;
mod list;
mod loops;

use axum::Router;

use crate::web::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(list::PATH, list::route())
        .route(loops::PATH, loops::route())
        .route(export::PATH, export::route())
        .route(detail::PATH, detail::route())
        .route(image::PATH, image::route())
}
