//! `GET /api/get-feedback-prompts`: the feedback prompts as the loop uses them.

use std::path::{Path, PathBuf};

use axum::extract::{Extension, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::MethodRouter;
use serde_json::json;

use crate::config::ConfigHandle;
use crate::web::config_persistence::read_section;
use crate::web::environ::RequestFacts;
use crate::web::errors;
use crate::web::limiter::Policy;
use crate::web::notify_settings::feedback_prompts;
use crate::web::routes::get;
use crate::web::settings::CONFIG_FILE_ENV;
use crate::web::state::AppState;

use super::reply;

pub(super) const PATH: &str = "/api/get-feedback-prompts";

pub(super) fn route() -> MethodRouter<AppState> {
    get(get_feedback_prompts, Policy::Default)
}

/// `str(config_file.absolute())`: the path made absolute with the working directory, without
/// resolving links or `..`.
///
/// The path is the one of the manager. A handle without a manager has no file of its own, but the
/// process may have loaded its settings from the file that `CONFIG_FILE_ENV` names, and that is
/// the file to report. With neither the text is empty.
fn config_file_text(config: &ConfigHandle) -> String {
    let named_by_env = || {
        std::env::var_os(CONFIG_FILE_ENV)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    let Some(path) = config.path().or_else(named_by_env) else {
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
                    "override_env": CONFIG_FILE_ENV,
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
