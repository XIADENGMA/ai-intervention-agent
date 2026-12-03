//! `GET /api/get-feedback-prompts`: the feedback prompts as the loop uses them.

use std::path::{Path, PathBuf};

use axum::extract::{Extension, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::MethodRouter;
use serde_json::json;

use crate::config::ConfigHandle;
use crate::config::env::ENV_CONFIG_FILE;
use crate::web::config_persistence::read_section;
use crate::web::environ::RequestFacts;
use crate::web::errors;
use crate::web::limiter::Policy;
use crate::web::notify_settings::feedback_prompts;
use crate::web::routes::get;
use crate::web::state::AppState;

use super::reply;

pub(super) const PATH: &str = "/api/get-feedback-prompts";

pub(super) fn route() -> MethodRouter<AppState> {
    get(get_feedback_prompts, Policy::Default)
}

/// `str(config_file.absolute())`: the path made absolute with the working directory, without
/// resolving links or `..`.
///
/// The path is the one of the manager. A handle without a manager has no file, and the text is
/// empty.
fn config_file_text(config: &ConfigHandle) -> String {
    let Some(path) = config.path() else {
        return String::new();
    };
    let absolute: PathBuf = std::path::absolute(&path).unwrap_or(path);
    Path::new(&absolute).to_string_lossy().into_owned()
}

/// `get_feedback_prompts_api`. A read changes nothing, so the page may retry it.
async fn get_feedback_prompts(
    State(state): State<AppState>,
    Extension(facts): Extension<RequestFacts>,
) -> Response {
    let lang = reply::language(&state, &facts);
    let work = tokio::task::spawn_blocking({
        let state = state.clone();
        move || {
            let section = read_section(&state.config, "feedback");
            (feedback_prompts(&section), config_file_text(&state.config))
        }
    })
    .await;
    match reply::joined(work, "reading the feedback prompts") {
        Some((Some(config), config_file)) => errors::json(
            StatusCode::OK,
            &json!({
                "status": "success",
                "config": config,
                "meta": {
                    "config_file": config_file,
                    "override_env": ENV_CONFIG_FILE,
                },
            }),
        ),
        Some((None, _)) => {
            tracing::error!("a prompt of the feedback section is not text");
            reply::failure(lang, "notify.getFailed")
        }
        None => reply::failure(lang, "notify.getFailed"),
    }
}
