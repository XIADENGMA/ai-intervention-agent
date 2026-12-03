//! `POST /api/update-language`: choose the language of the page and keep it in the config file.
//!
//! The body must be a JSON object. Without `language` in it the choice is `auto`, which follows
//! the language of the browser. A language outside the four that the page speaks is refused with
//! a `400` and changes nothing.

use axum::Router;
use axum::extract::{Extension, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::post;
use serde_json::{Map, Value, json};

use crate::config::pyrepr::py_str;
use crate::i18n::get_locale_message;
use crate::pycompat::strip;
use crate::web::body::RequiredJsonObject;
use crate::web::environ::RequestFacts;
use crate::web::errors;
use crate::web::limiter::{Policy, limited};
use crate::web::state::AppState;

use super::misc::request_lang;

/// The values of `language` that the page speaks.
const SUPPORTED: [&str; 4] = ["auto", "en", "zh-CN", "zh-TW"];

pub fn routes() -> Router<AppState> {
    Router::new().route(
        "/api/update-language",
        limited(post(update_language), Policy::Per("30 per minute")),
    )
}

/// `str(data.get("language", "auto")).strip()`: a value that is no text is written as Python
/// writes it, so it can never name a language, and the refusal shows it.
fn requested_language(body: &Map<String, Value>) -> String {
    match body.get("language") {
        Some(value) => strip(&py_str(value)).to_owned(),
        None => "auto".to_owned(),
    }
}

/// What the answer to a refused language says. The text is Chinese in every language of the page.
fn unsupported_body(lang: &str) -> Value {
    json!({ "status": "error", "message": format!("不支持的语言: {lang}") })
}

async fn update_language(
    State(state): State<AppState>,
    Extension(facts): Extension<RequestFacts>,
    RequiredJsonObject(body): RequiredJsonObject,
) -> Response {
    let lang = requested_language(&body);
    if !SUPPORTED.contains(&lang.as_str()) {
        return errors::json(StatusCode::BAD_REQUEST, &unsupported_body(&lang));
    }
    let config = state.config.clone();
    let chosen = lang.clone();
    // The manager's lock may be held by a write that another thread started, so the change
    // stays off the runtime threads.
    let saved = tokio::task::spawn_blocking(move || {
        let mut change = Map::new();
        change.insert("language".to_owned(), Value::String(chosen));
        config
            .update("web_ui", &change)
            .map(|_| config.on_disk_config_invalid())
    })
    .await;
    match saved {
        Ok(Ok(not_persisted)) => {
            let mut answer = json!({ "status": "success", "language": lang });
            if not_persisted {
                tracing::warn!(
                    "the language changed in memory only: the config file cannot be read, so nothing was written"
                );
                answer["persisted"] = Value::Bool(false);
            }
            errors::json(StatusCode::OK, &answer)
        }
        Ok(Err(error)) => failed(&state, &facts, &error.to_string()),
        Err(error) => failed(&state, &facts, &error.to_string()),
    }
}

/// The `500` of a change that failed. A write that fails on disk is not one of these: it
/// happens later, on the thread that saves.
fn failed(state: &AppState, facts: &RequestFacts, reason: &str) -> Response {
    tracing::error!("could not update the language setting: {reason}");
    errors::json(
        StatusCode::INTERNAL_SERVER_ERROR,
        &json!({
            "status": "error",
            "message": get_locale_message("notify.updateFailed", request_lang(state, facts), &[]),
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(value: Value) -> Map<String, Value> {
        match value {
            Value::Object(map) => map,
            other => panic!("not an object: {other}"),
        }
    }

    #[test]
    fn the_requested_language_is_the_text_of_the_value_without_white_space() {
        let cases: [(Value, &str); 9] = [
            (json!({}), "auto"),
            (json!({"language": "en"}), "en"),
            (json!({"language": "  zh-CN\n"}), "zh-CN"),
            (json!({"language": null}), "None"),
            (json!({"language": true}), "True"),
            (json!({"language": 1.5}), "1.5"),
            (json!({"language": 7}), "7"),
            (json!({"language": ["en"]}), "['en']"),
            (json!({"language": {"a": 1}}), "{'a': 1}"),
        ];
        for (input, want) in cases {
            assert_eq!(requested_language(&body(input.clone())), want, "{input}");
        }
    }

    #[test]
    fn only_four_languages_are_supported_and_case_matters() {
        for ok in ["auto", "en", "zh-CN", "zh-TW"] {
            assert!(SUPPORTED.contains(&ok), "{ok}");
        }
        for bad in ["", "EN", "zh-cn", "fr", "None"] {
            assert!(!SUPPORTED.contains(&bad), "{bad}");
        }
    }

    #[test]
    fn a_refusal_names_the_text() {
        assert_eq!(
            unsupported_body("xx"),
            json!({"status": "error", "message": "不支持的语言: xx"})
        );
    }
}
