//! `GET /api/skills`: the data of the `/` picker of the reply box.
//!
//! The catalog lists the skills and the custom commands that the directories of the setting
//! `feedback.skill_dirs` hold. It carries names, short texts and short labels of the sources, and
//! never the content of a file or an absolute path. The server keeps a scan for thirty seconds.

use axum::Router;
use axum::extract::{Extension, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde_json::json;

use super::get;
use super::misc::request_lang;
use crate::config::dirs::{safe_cwd, safe_home};
use crate::i18n::get_locale_message;
use crate::skills::CACHE_TTL_SECONDS;
use crate::web::environ::RequestFacts;
use crate::web::errors;
use crate::web::limiter::Policy;
use crate::web::state::AppState;

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/skills", get(get_skills, Policy::Per("60 per minute")))
}

async fn get_skills(
    State(state): State<AppState>,
    Extension(facts): Extension<RequestFacts>,
) -> Response {
    let scan = {
        let state = state.clone();
        // The scan reads the disk, and it may take up to its time budget.
        tokio::task::spawn_blocking(move || {
            let configured = json!(state.config.snapshot().feedback.skill_dirs);
            let (home, cwd) = (safe_home(), safe_cwd());
            let clock = || state.clock.monotonic_seconds();
            state
                .skills
                .get_catalog(
                    &configured,
                    home.as_deref(),
                    cwd.as_deref(),
                    CACHE_TTL_SECONDS,
                    &clock,
                )
                .to_json()
        })
        .await
    };
    match scan {
        Ok(mut body) => {
            body["status"] = json!("success");
            errors::json(StatusCode::OK, &body)
        }
        Err(error) => {
            tracing::error!("could not list the skills: {error}");
            errors::json(
                StatusCode::INTERNAL_SERVER_ERROR,
                &json!({
                    "status": "error",
                    "message": get_locale_message(
                        "feedback.serverError",
                        request_lang(&state, &facts),
                        &[],
                    ),
                }),
            )
        }
    }
}
