//! `POST /api/update-feedback-config` and `POST /api/reset-feedback-config`: change the feedback
//! settings, or put them back to the defaults.
//!
//! Both answer with texts that Python writes in Chinese in the route, so the texts here do not
//! follow the language of the request. Only the refusal of a value and the failure do.

use axum::extract::{Extension, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{MethodRouter, post};
use serde_json::{Map, Value, json};

use crate::web::body::{RequiredJsonObject, invalid_value_response};
use crate::web::config_persistence::{persistence_note, read_section};
use crate::web::environ::RequestFacts;
use crate::web::errors;
use crate::web::limiter::{Policy, limited};
use crate::web::notify_settings::{FeedbackPlan, feedback_defaults, plan_feedback_update};
use crate::web::state::AppState;

use super::reply;

pub(super) const UPDATE_PATH: &str = "/api/update-feedback-config";
pub(super) const RESET_PATH: &str = "/api/reset-feedback-config";

pub(super) fn update_route() -> MethodRouter<AppState> {
    limited(post(update_feedback_config), Policy::Per("30 per minute"))
}

pub(super) fn reset_route() -> MethodRouter<AppState> {
    limited(post(reset_feedback_config), Policy::Per("10 per minute"))
}

const NOTHING_TO_CHANGE: &str = "无可识别的更新字段";
const UPDATED: &str = "反馈配置已更新";
const RESET: &str = "反馈配置已重置为默认值";

/// What the blocking work found, for the part that answers.
enum Outcome {
    Refused(Vec<String>),
    NothingToChange,
    /// The change is made. The note says when the file cannot take it.
    Done(Map<String, Value>),
    Failed,
}

/// `update_feedback_config`. Every field is checked before one is written, so a body with one
/// bad field changes nothing.
async fn update_feedback_config(
    State(state): State<AppState>,
    Extension(facts): Extension<RequestFacts>,
    RequiredJsonObject(body): RequiredJsonObject,
) -> Response {
    let lang = reply::language(&state, &facts);
    let work = tokio::task::spawn_blocking({
        let state = state.clone();
        move || change_feedback(&state, &body)
    })
    .await;
    let outcome = reply::joined(work, "changing the feedback settings").unwrap_or(Outcome::Failed);
    match outcome {
        Outcome::Refused(fields) => invalid_value_response(&fields, lang),
        Outcome::NothingToChange => errors::json(
            StatusCode::OK,
            &json!({"status": "success", "message": NOTHING_TO_CHANGE}),
        ),
        Outcome::Done(note) => answer(UPDATED, note, None),
        Outcome::Failed => reply::failure(lang, "notify.updateFailed"),
    }
}

fn change_feedback(state: &AppState, body: &Map<String, Value>) -> Outcome {
    let section = read_section(&state.config, "feedback");
    match plan_feedback_update(body, &section) {
        FeedbackPlan::Refused(fields) => {
            tracing::warn!(
                "the feedback update is refused, the values of {fields:?} cannot be used"
            );
            Outcome::Refused(fields)
        }
        FeedbackPlan::NothingToChange => Outcome::NothingToChange,
        FeedbackPlan::Update(after) => save_feedback(state, &after),
    }
}

/// `reset_feedback_config`: nine settings go back to their defaults, and the other keys of the
/// section stay.
async fn reset_feedback_config(
    State(state): State<AppState>,
    Extension(facts): Extension<RequestFacts>,
) -> Response {
    let lang = reply::language(&state, &facts);
    let work = tokio::task::spawn_blocking({
        let state = state.clone();
        move || {
            let mut section = read_section(&state.config, "feedback");
            section.extend(feedback_defaults());
            save_feedback(&state, &section)
        }
    })
    .await;
    match reply::joined(work, "resetting the feedback settings").unwrap_or(Outcome::Failed) {
        Outcome::Done(note) => answer(RESET, note, Some(feedback_defaults())),
        _ => reply::failure(lang, "notify.updateFailed"),
    }
}

fn save_feedback(state: &AppState, section: &Map<String, Value>) -> Outcome {
    match state.config.update("feedback", section) {
        Ok(_) => {
            let note = persistence_note(&state.config);
            if note.is_empty() {
                tracing::info!("the feedback settings are saved");
            } else {
                tracing::warn!(
                    "the feedback settings are changed in memory only, the config file cannot be parsed"
                );
            }
            Outcome::Done(note)
        }
        Err(error) => {
            tracing::error!("the feedback section was not saved: {error}");
            Outcome::Failed
        }
    }
}

/// The `200` of a change: the status, the text, the defaults of a reset, and the note.
fn answer(
    message: &str,
    note: Map<String, Value>,
    defaults: Option<Map<String, Value>>,
) -> Response {
    let mut body = Map::new();
    body.insert("status".to_owned(), json!("success"));
    body.insert("message".to_owned(), json!(message));
    if let Some(defaults) = defaults {
        body.insert("defaults".to_owned(), Value::Object(defaults));
    }
    body.extend(note);
    errors::json(StatusCode::OK, &Value::Object(body))
}
