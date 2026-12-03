//! `POST /api/update-notification-config`: change some of the notification settings.
//!
//! The body names the settings to change, each in the camelCase of the page or the snake_case of
//! the file. `web::notify_settings` decides what a body means. This module carries the decision
//! out: the manager takes the change at once, then the section of the config takes it, and the
//! config file follows after the usual pause.

use axum::extract::{Extension, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{MethodRouter, post};
use serde_json::{Map, Value, json};

use crate::i18n::get_locale_message;
use crate::web::body::{RequiredJsonObject, invalid_value_response};
use crate::web::config_persistence::{persistence_note, read_section};
use crate::web::environ::RequestFacts;
use crate::web::errors;
use crate::web::limiter::{Policy, limited};
use crate::web::notify_settings::{NotificationPlan, plan_notification_update};
use crate::web::state::AppState;

use super::reply;

pub(super) const PATH: &str = "/api/update-notification-config";

pub(super) fn route() -> MethodRouter<AppState> {
    limited(post(update_notification_config), Policy::Default)
}

/// What the blocking work found, for the part that answers.
enum Outcome {
    Refused(Vec<String>),
    NothingToChange,
    /// The change is made. The note says when the file cannot take it.
    Updated(Map<String, Value>),
    Failed,
}

/// `update_notification_config`.
async fn update_notification_config(
    State(state): State<AppState>,
    Extension(facts): Extension<RequestFacts>,
    RequiredJsonObject(body): RequiredJsonObject,
) -> Response {
    let lang = reply::language(&state, &facts);
    let work = tokio::task::spawn_blocking({
        let state = state.clone();
        move || change_settings(&state, &body)
    })
    .await;
    let outcome =
        reply::joined(work, "changing the notification settings").unwrap_or(Outcome::Failed);
    match outcome {
        Outcome::Refused(fields) => invalid_value_response(&fields, lang),
        Outcome::NothingToChange => errors::json(
            StatusCode::OK,
            &json!({
                "status": "success",
                "message": get_locale_message("notify.noUpdateFields", lang, &[]),
            }),
        ),
        Outcome::Updated(note) => {
            let mut answer = Map::new();
            answer.insert("status".to_owned(), json!("success"));
            answer.insert(
                "message".to_owned(),
                json!(get_locale_message("notify.configUpdated", lang, &[])),
            );
            answer.extend(note);
            errors::json(StatusCode::OK, &Value::Object(answer))
        }
        Outcome::Failed => reply::failure(lang, "notify.updateFailed"),
    }
}

fn change_settings(state: &AppState, body: &Map<String, Value>) -> Outcome {
    let section = read_section(&state.config, "notification");
    match plan_notification_update(body, &section) {
        NotificationPlan::Refused(fields) => {
            tracing::warn!(
                "the notification update is refused, the values of {fields:?} cannot be used"
            );
            Outcome::Refused(fields)
        }
        NotificationPlan::NothingToChange => {
            tracing::info!("the notification update names no setting, nothing is changed");
            Outcome::NothingToChange
        }
        NotificationPlan::Failed => {
            tracing::error!("a number of the notification section cannot be read");
            Outcome::Failed
        }
        NotificationPlan::Update(update) => {
            state
                .notifier
                .update_config(|config| update.apply_to(config));
            match state.config.update("notification", &update.section) {
                Ok(_) => {
                    let note = persistence_note(&state.config);
                    if note.is_empty() {
                        tracing::info!("the notification settings are updated");
                    } else {
                        tracing::warn!(
                            "the notification settings are updated in memory only, the config file cannot be parsed"
                        );
                    }
                    Outcome::Updated(note)
                }
                Err(error) => {
                    tracing::error!("the notification section was not saved: {error}");
                    Outcome::Failed
                }
            }
        }
    }
}
