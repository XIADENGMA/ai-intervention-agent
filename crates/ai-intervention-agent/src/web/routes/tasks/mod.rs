//! The routes of the tasks: the list, the loop ledger, the export, one task and the images of its
//! prompt, and the routes that change a task.
//!
//! `web::task_view` holds the serializer and the helpers. `write_router` holds the routes that
//! create, extend, freeze, activate, close and answer a task.

mod activate;
mod close;
mod create;
mod detail;
mod export;
mod extend;
mod freeze;
mod image;
mod list;
mod loops;
mod submit;

use axum::Router;

use crate::web::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(list::PATH, list::route())
        .route(loops::PATH, loops::route())
        .route(export::PATH, export::route())
        .route(detail::PATH, detail::route())
        .route(image::PATH, image::route())
        .merge(write_router())
}

/// The routes that change tasks. `POST /api/tasks` shares its path with the list route, and the
/// router merges the two by method.
pub fn write_router() -> Router<AppState> {
    Router::new()
        .route(create::PATH, create::route())
        .route(extend::PATH, extend::route())
        .route(freeze::PATH, freeze::route())
        .route(activate::PATH, activate::route())
        .route(close::PATH, close::route())
        .route(submit::PATH, submit::route())
}
