//! The rules of the Submit button, of the answer that a countdown sends, and of the card that says
//! the service stopped.
//!
//! Replaces the decisions in `submitFeedback`, `isSubmitTargetStillCurrent`, `_classifyFetchError`
//! and `_classifyHttpResponse` of `app.js`, in `_showSubmitFailure` and `submitTaskFeedback` of
//! `multi_task.js`, and the text rule of `_restoreCardText`. The page that carries them out reads
//! the elements, sends the requests and writes the status line. Nothing here touches a page.
//!
//! A text that the old page writes with `t(key)` is a [`Said::Key`], so the caller translates it.
//! A text that came from the server is a [`Said::Text`] and is shown as it is.

use aiia_types::{ExtendReason, ExtendRequest, ExtendResult};
use serde_json::{Map, Value};

use crate::countdown::TYPING_EXTEND_SECONDS;
use crate::{js, jscompat};

/// The wait for the answer to a submit (`fetchWithTimeout(..., 30000)`).
pub const SUBMIT_TIMEOUT_MS: u32 = 30_000;
/// The wait for the answer to the stop request.
pub const CLOSE_TIMEOUT_MS: u32 = 10_000;
/// The page reloads this long after a stop request that did not stop the service.
pub const CLOSE_RELOAD_DELAY_MS: u32 = 2_000;
/// An answer that the server took is followed by a read of the task list this long after, when the
/// task stream is not connected.
pub const REFRESH_AFTER_ANSWER_MS: u32 = 200;

/// The keys of the `status.*` texts that this slice shows.
pub mod keys {
    pub const SUBMIT_EMPTY: &str = "status.submitEmpty";
    pub const SUBMITTING: &str = "status.submitting";
    pub const SUBMIT_FAILED: &str = "status.submitFailed";
    pub const NETWORK_ERROR: &str = "status.networkError";
    pub const REQUEST_TIMEOUT: &str = "status.requestTimeout";
    pub const NETWORK_OFFLINE: &str = "status.networkOffline";
    pub const SERVER_RESPONSE_INVALID: &str = "status.serverResponseInvalid";
    pub const UI_RENDERING_ERROR: &str = "status.uiRenderingError";
    pub const UNAUTHORIZED: &str = "status.unauthorized";
    pub const BAD_GATEWAY: &str = "status.badGateway";
    pub const SERVICE_OVERLOADED: &str = "status.serviceOverloaded";
    pub const GATEWAY_TIMEOUT: &str = "status.gatewayTimeout";
    pub const SERVICE_UNAVAILABLE: &str = "status.serviceUnavailable";
    pub const CLOSING: &str = "status.closingWebUI";
    pub const CLOSE_FAILED: &str = "status.closeFailed";
    pub const CLOSE_UI_FAILED: &str = "status.closeUIFailed";
    pub const CLOSED_TITLE: &str = "status.closedTitle";
    pub const CLOSED_HINT: &str = "status.closedHint";
    /// The key of the title of the waiting page, which the closed card points at its own text.
    pub const COUNTDOWN_TITLE: &str = "page.countdown";
}

/// A failed request as the page sees it: the `name` and `message` of the error that `fetch` or
/// `response.json()` rejected with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchFailure {
    pub name: String,
    pub message: String,
}

impl FetchFailure {
    pub fn new(name: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            message: message.into(),
        }
    }

    /// What `fetch` rejects with when the network fails.
    pub fn type_error(message: impl Into<String>) -> Self {
        Self::new("TypeError", message)
    }

    /// What `response.json()` rejects with when the body is not JSON.
    pub fn syntax_error(message: impl Into<String>) -> Self {
        Self::new("SyntaxError", message)
    }

    /// What `AbortSignal.timeout` rejects with. It is not an `AbortError`, so the old page shows
    /// the plain network message for a request that ran out of time.
    pub fn timeout(message: impl Into<String>) -> Self {
        Self::new("TimeoutError", message)
    }
}

/// `_classifyFetchError`: the key of the text for a request that failed before any answer came.
pub fn classify_fetch_error(error: Option<&FetchFailure>) -> &'static str {
    let Some(error) = error else {
        return keys::NETWORK_ERROR;
    };
    let message = jscompat::to_lower_case(&error.message);
    if error.name == "AbortError" {
        return keys::REQUEST_TIMEOUT;
    }
    if error.name == "TypeError"
        && (message.contains("failed to fetch")
            || message.contains("networkerror")
            || message.contains("load failed"))
    {
        return keys::NETWORK_OFFLINE;
    }
    if error.name == "SyntaxError" {
        return keys::SERVER_RESPONSE_INVALID;
    }
    if error.name == "TypeError" {
        return keys::UI_RENDERING_ERROR;
    }
    keys::NETWORK_ERROR
}

/// `_classifyHttpResponse`: the key of the text for a refusal that the status explains, or none
/// when the server's own sentence is the better one.
pub fn classify_http_status(status: u16) -> Option<&'static str> {
    match status {
        401 | 403 => Some(keys::UNAUTHORIZED),
        502 => Some(keys::BAD_GATEWAY),
        503 => Some(keys::SERVICE_OVERLOADED),
        504 => Some(keys::GATEWAY_TIMEOUT),
        500..=599 => Some(keys::SERVICE_UNAVAILABLE),
        _ => None,
    }
}

/// `encodeURIComponent(id)` is what the old page puts into every task address.
fn path_id(id: &str) -> String {
    js::encode_uri_component(id)
}

/// The address that the Submit button posts to: the task on screen, or the legacy route when no
/// task is on screen. An empty id counts as none.
pub fn submit_url(target: Option<&str>) -> String {
    match target.filter(|id| !id.is_empty()) {
        Some(id) => task_submit_url(id),
        None => "/api/submit".to_owned(),
    }
}

/// `/api/tasks/{id}/submit`.
pub fn task_submit_url(task_id: &str) -> String {
    format!("/api/tasks/{}/submit", path_id(task_id))
}

/// `/api/tasks/{id}/extend`.
pub fn extend_url(task_id: &str) -> String {
    format!("/api/tasks/{}/extend", path_id(task_id))
}

/// The body that typing sends to ask for more time: `{"seconds":60,"reason":"typing"}`.
pub fn typing_extend_request() -> ExtendRequest {
    ExtendRequest {
        seconds: TYPING_EXTEND_SECONDS,
        reason: ExtendReason::Typing,
    }
}

/// The answer of an extension request as `maybeAutoExtendCountdownForTyping` reads it: property by
/// property, with the truthiness of JavaScript, and without a check of the types that the server
/// promises. `ExtendResult` would not read `{"code": "extends_limit_reached"}`, which has no
/// `success`, and the old page blocks the task on it. A time that is not a number is none, which
/// the countdown reads as not a number, as the old arithmetic does.
pub fn read_extend_result(body: &Value) -> ExtendResult {
    let seconds = |name: &str| {
        body.get(name)
            .and_then(Value::as_f64)
            .filter(|value| value.is_finite())
            .map(|value| value as i64)
    };
    ExtendResult {
        success: body.get("success").is_some_and(js::truthy),
        code: body.get("code").and_then(Value::as_str).map(str::to_owned),
        new_remaining_time: seconds("new_remaining_time"),
        new_auto_resubmit_timeout: seconds("new_auto_resubmit_timeout"),
        ..ExtendResult::default()
    }
}

/// `findFirstOpenTask(tasks, answered)`: the id of the first task that is not completed and is not
/// the one that was just answered. The answered task stays in the list until the next read, so it
/// must be skipped. `tasks` are the `(id, status)` pairs of the page's list, in order.
pub fn next_open_task_id<'a>(
    tasks: impl IntoIterator<Item = (&'a str, &'a str)>,
    answered: &str,
) -> Option<&'a str> {
    tasks
        .into_iter()
        .find(|(id, status)| *status != COMPLETED && *id != answered)
        .map(|(id, _)| id)
}

/// The status that ends a task.
const COMPLETED: &str = "completed";

/// `isSubmitTargetStillCurrent`: an answer that was sent for `target` may clean up the form only
/// while the same task is on screen. No target means that no task was on screen.
pub fn target_still_current(target: Option<&str>, active: Option<&str>) -> bool {
    let active = active.filter(|id| !id.is_empty());
    match target.filter(|id| !id.is_empty()) {
        Some(target) => active == Some(target),
        None => active.is_none(),
    }
}

/// `answeredOnScreen` of `submitTaskFeedback`: the task is the active one, or none is active. It
/// is read when the call starts and not again.
pub fn answered_on_screen(active: Option<&str>, task_id: &str) -> bool {
    match active.filter(|id| !id.is_empty()) {
        None => true,
        Some(active) => active == task_id,
    }
}

/// An answer with no text, no option and no image says nothing. `text` is trimmed already.
pub fn is_empty_answer(text: &str, options: usize, images: usize) -> bool {
    text.is_empty() && options == 0 && images == 0
}

/// `JSON.stringify(selectedOptions)`.
pub fn selected_options_json(options: &[String]) -> String {
    serde_json::to_string(options).unwrap_or_else(|_| "[]".to_owned())
}

/// The value of one field of the form that carries an answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldValue {
    Text(String),
    /// The file of the image at this index of the list that was sent in.
    Image(usize),
}

/// One field of the form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub value: FieldValue,
}

/// The form of an answer, in the order of the old page: `feedback_text`, `selected_options`, then
/// `auto_resubmit` for the resubmit prompt alone, then one `image_<index>` for each image that has
/// a file. The index is the place in the list, so an image that was dropped leaves a gap.
/// `has_file[i]` says whether the image at `i` has a file.
pub fn answer_fields(
    text: &str,
    options: &[String],
    only_prompt: bool,
    has_file: &[bool],
) -> Vec<Field> {
    let mut fields = vec![
        Field {
            name: "feedback_text".to_owned(),
            value: FieldValue::Text(text.to_owned()),
        },
        Field {
            name: "selected_options".to_owned(),
            value: FieldValue::Text(selected_options_json(options)),
        },
    ];
    if only_prompt {
        fields.push(Field {
            name: "auto_resubmit".to_owned(),
            value: FieldValue::Text("1".to_owned()),
        });
    }
    for (index, has) in has_file.iter().enumerate() {
        if *has {
            fields.push(Field {
                name: format!("image_{index}"),
                value: FieldValue::Image(index),
            });
        }
    }
    fields
}

/// What the status line says: the translation of a key, or a sentence that is shown as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    Key(&'static str),
    Text(String),
}

/// A value that is written to `textContent`: `null` and `undefined` become the empty string, and
/// anything else becomes its `String(...)`.
pub fn text_content(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(value) => js::to_js_string(value),
    }
}

/// `_showSubmitFailure`: the words for an answer that did not go through. A failed request is
/// described by its error. A refusal is described by its status, then by the sentence of the
/// server when it is a text, then by the generic one.
pub fn failure_said(
    status: Option<u16>,
    result: Option<&Value>,
    error: Option<&FetchFailure>,
) -> Said {
    if let Some(error) = error {
        return Said::Key(classify_fetch_error(Some(error)));
    }
    if let Some(key) = status.and_then(classify_http_status) {
        return Said::Key(key);
    }
    match result.and_then(|result| result.get("message")) {
        Some(Value::String(text)) if !text.is_empty() => Said::Text(text.clone()),
        _ => Said::Key(keys::SUBMIT_FAILED),
    }
}

/// The body of an answer. `response.json()` rejects when the text is not JSON.
#[derive(Debug, Clone, PartialEq)]
pub enum ReplyBody {
    Json(Value),
    Unreadable,
}

/// The answer to a POST of an answer.
#[derive(Debug, Clone, PartialEq)]
pub struct Reply {
    pub status: u16,
    pub body: ReplyBody,
}

impl Reply {
    /// Read the text of an answer as `response.json()` does.
    pub fn from_text(status: u16, body: &str) -> Self {
        let body = match jscompat::parse_json(body) {
            Ok(value) => ReplyBody::Json(value),
            Err(_) => ReplyBody::Unreadable,
        };
        Self { status, body }
    }

    /// The status is 2xx.
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// What reading `.message` of a `null` answer throws: a `TypeError` that the old page shows as a
/// rendering error.
fn null_message_error() -> FetchFailure {
    FetchFailure::type_error("Cannot read properties of null (reading 'message')")
}

fn empty_object() -> Value {
    Value::Object(Map::new())
}

/// How the Submit button's request ended (`submitFeedback`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ButtonOutcome {
    /// The server took the answer. Show `message` as a success, clean up the form when the task is
    /// still the one on screen, forget what was saved for the task, and read the task list.
    Sent { message: String },
    /// The server refused. Show `said` as an error. For a 404 or a 409 read the task list after.
    Refused { said: Said, refresh: bool },
    /// The page threw while it handled the answer. Show the text of the failure as an error.
    Failed { key: &'static str },
}

/// The decision of `submitFeedback` once the answer is in. A body that is not JSON is only an
/// error for a 2xx. An answer of `null` makes the old page read a property of `null`, which throws.
pub fn button_outcome(reply: &Reply) -> ButtonOutcome {
    let ok = reply.ok();
    let result = match &reply.body {
        ReplyBody::Json(value) => value.clone(),
        ReplyBody::Unreadable if ok => {
            return ButtonOutcome::Failed {
                key: classify_fetch_error(Some(&FetchFailure::syntax_error(
                    "Unexpected end of JSON input",
                ))),
            };
        }
        ReplyBody::Unreadable => empty_object(),
    };
    let threw = || ButtonOutcome::Failed {
        key: classify_fetch_error(Some(&null_message_error())),
    };
    if ok {
        if result.is_null() {
            return threw();
        }
        return ButtonOutcome::Sent {
            message: text_content(result.get("message")),
        };
    }
    if let Some(key) = classify_http_status(reply.status) {
        return ButtonOutcome::Refused {
            said: Said::Key(key),
            refresh: false,
        };
    }
    if result.is_null() {
        return threw();
    }
    let said = match result.get("message") {
        Some(message) if js::truthy(message) => Said::Text(text_content(Some(message))),
        _ => Said::Key(keys::SUBMIT_FAILED),
    };
    ButtonOutcome::Refused {
        said,
        refresh: matches!(reply.status, 404 | 409),
    }
}

/// How the request of `submitTaskFeedback` ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskOutcome {
    /// `data.success` is true: the countdown, the saved state and the form of the task go, and the
    /// next task may open.
    Accepted,
    /// The resubmit prompt met a 409 `task_already_answered`: another window answered first, so
    /// nothing was lost and nothing is shown.
    AnsweredElsewhere,
    /// The task was on screen and the server refused. Show `said` as an error. For a 404 or a 409
    /// read the task list, without waiting for it.
    Refused { said: Said, refresh: bool },
    /// The task was in the background and the server refused. The page only logs it.
    NotAnsweredInBackground { status: u16 },
}

/// The decision of `submitTaskFeedback` once the answer is in. `Err` is the rejection of
/// `response.json()` for a 2xx whose body is not JSON.
pub fn task_outcome(
    reply: &Reply,
    answered_on_screen: bool,
    only_prompt: bool,
) -> Result<TaskOutcome, FetchFailure> {
    let data = match &reply.body {
        ReplyBody::Json(value) if js::truthy(value) => value.clone(),
        ReplyBody::Json(_) => empty_object(),
        ReplyBody::Unreadable if reply.ok() => {
            return Err(FetchFailure::syntax_error("Unexpected end of JSON input"));
        }
        ReplyBody::Unreadable => empty_object(),
    };
    if data.get("success").is_some_and(js::truthy) {
        return Ok(TaskOutcome::Accepted);
    }
    if only_prompt
        && reply.status == 409
        && data.get("error") == Some(&Value::String("task_already_answered".to_owned()))
    {
        return Ok(TaskOutcome::AnsweredElsewhere);
    }
    if answered_on_screen {
        return Ok(TaskOutcome::Refused {
            said: failure_said(Some(reply.status), Some(&data), None),
            refresh: matches!(reply.status, 404 | 409),
        });
    }
    Ok(TaskOutcome::NotAnsweredInBackground {
        status: reply.status,
    })
}

/// What the page says when the request of `submitTaskFeedback` failed or its answer was not
/// readable. A task in the background stays silent.
pub fn task_failure_said(answered_on_screen: bool, error: &FetchFailure) -> Option<Said> {
    answered_on_screen.then(|| Said::Key(classify_fetch_error(Some(error))))
}

/// The text of a card line that the card gave back. `key` is the `data-i18n` that the line had
/// before the card, `text` is the text it had. The page writes `text` when the key is gone and
/// when the key has no translation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoredText {
    /// The value of `data-i18n` to write back, or none when the line had no key.
    pub attribute: Option<String>,
    pub text: String,
}

/// `_restoreCardText`.
pub fn restored_card_text(
    key: Option<&str>,
    text: &str,
    translate: impl Fn(&str) -> String,
) -> RestoredText {
    let key = key.filter(|key| !key.is_empty());
    let translated = match key {
        Some(key) => translate(key),
        None => text.to_owned(),
    };
    let shown = if Some(translated.as_str()) == key {
        text.to_owned()
    } else {
        translated
    };
    RestoredText {
        attribute: key.map(str::to_owned),
        text: shown,
    }
}

/// The check mark that takes the place of the hourglass on the closed card, as `innerHTML`. The
/// white space is part of it: it is the text nodes that the old page writes.
pub const CLOSED_ICON_HTML: &str = "\n      <svg width=\"72\" height=\"72\" viewBox=\"0 0 48 48\" fill=\"none\" aria-hidden=\"true\">\n        <circle cx=\"24\" cy=\"24\" r=\"21\" stroke=\"var(--success-500, #22c55e)\" stroke-width=\"3\" opacity=\"0.35\"/>\n        <path d=\"M15 24.5L21 30.5L33 18.5\" stroke=\"var(--success-500, #22c55e)\" stroke-width=\"3.5\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>\n      </svg>\n    ";

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn reply(status: u16, body: &str) -> Reply {
        Reply::from_text(status, body)
    }

    #[test]
    fn an_empty_id_is_no_task() {
        assert_eq!(submit_url(Some("")), "/api/submit");
        assert_eq!(submit_url(None), "/api/submit");
        assert_eq!(submit_url(Some("a b")), "/api/tasks/a%20b/submit");
    }

    #[test]
    fn the_form_names_its_images_by_their_place_in_the_list() {
        let fields = answer_fields("hi", &["Yes".to_owned()], true, &[true, false, true]);
        let names: Vec<&str> = fields.iter().map(|field| field.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "feedback_text",
                "selected_options",
                "auto_resubmit",
                "image_0",
                "image_2"
            ]
        );
        assert_eq!(fields[4].value, FieldValue::Image(2));
        assert_eq!(
            fields[1].value,
            FieldValue::Text("[\"Yes\"]".to_owned()),
            "the options are written as JSON text"
        );
    }

    #[test]
    fn a_null_answer_is_a_rendering_error_unless_the_status_explains_it() {
        assert_eq!(
            button_outcome(&reply(200, "null")),
            ButtonOutcome::Failed {
                key: keys::UI_RENDERING_ERROR
            }
        );
        assert_eq!(
            button_outcome(&reply(400, "null")),
            ButtonOutcome::Failed {
                key: keys::UI_RENDERING_ERROR
            }
        );
        assert_eq!(
            button_outcome(&reply(502, "null")),
            ButtonOutcome::Refused {
                said: Said::Key(keys::BAD_GATEWAY),
                refresh: false
            }
        );
    }

    #[test]
    fn a_page_that_is_not_json_is_an_error_only_when_the_status_is_2xx() {
        assert_eq!(
            button_outcome(&reply(200, "<html>")),
            ButtonOutcome::Failed {
                key: keys::SERVER_RESPONSE_INVALID
            }
        );
        assert_eq!(
            button_outcome(&reply(409, "<html>")),
            ButtonOutcome::Refused {
                said: Said::Key(keys::SUBMIT_FAILED),
                refresh: true
            }
        );
        assert!(task_outcome(&reply(200, ""), true, false).is_err());
        assert_eq!(
            task_outcome(&reply(404, ""), true, false),
            Ok(TaskOutcome::Refused {
                said: Said::Key(keys::SUBMIT_FAILED),
                refresh: true
            })
        );
    }

    #[test]
    fn the_button_shows_any_truthy_message_and_the_task_route_only_a_text() {
        let body = json!({"message": 5}).to_string();
        assert_eq!(
            button_outcome(&reply(400, &body)),
            ButtonOutcome::Refused {
                said: Said::Text("5".to_owned()),
                refresh: false
            }
        );
        assert_eq!(
            task_outcome(&reply(400, &body), true, false),
            Ok(TaskOutcome::Refused {
                said: Said::Key(keys::SUBMIT_FAILED),
                refresh: false
            })
        );
    }

    #[test]
    fn the_resubmit_prompt_is_silent_when_another_window_answered_first() {
        let body = json!({"error": "task_already_answered"}).to_string();
        assert_eq!(
            task_outcome(&reply(409, &body), true, true),
            Ok(TaskOutcome::AnsweredElsewhere)
        );
        assert_eq!(
            task_outcome(&reply(409, &body), true, false),
            Ok(TaskOutcome::Refused {
                said: Said::Key(keys::SUBMIT_FAILED),
                refresh: true
            })
        );
        assert_eq!(
            task_outcome(&reply(409, &body), false, false),
            Ok(TaskOutcome::NotAnsweredInBackground { status: 409 })
        );
    }

    #[test]
    fn a_success_flag_of_any_truthy_value_takes_the_answer() {
        for body in [
            "{\"success\":true}",
            "{\"success\":1}",
            "{\"success\":\"yes\"}",
        ] {
            assert_eq!(
                task_outcome(&reply(200, body), false, false),
                Ok(TaskOutcome::Accepted)
            );
        }
        for body in ["{\"success\":false}", "{\"success\":0}", "null", "5", "[]"] {
            assert_ne!(
                task_outcome(&reply(200, body), true, false),
                Ok(TaskOutcome::Accepted),
                "{body}"
            );
        }
    }

    #[test]
    fn a_background_task_stays_silent_when_its_request_fails() {
        let error = FetchFailure::type_error("Failed to fetch");
        assert_eq!(task_failure_said(false, &error), None);
        assert_eq!(
            task_failure_said(true, &error),
            Some(Said::Key(keys::NETWORK_OFFLINE))
        );
    }

    #[test]
    fn a_card_text_without_a_translation_comes_back_as_it_was() {
        let none = |key: &str| key.to_owned();
        let kept = restored_card_text(Some("page.noContent.title"), "Waiting", none);
        assert_eq!(kept.text, "Waiting");
        assert_eq!(kept.attribute.as_deref(), Some("page.noContent.title"));
        let translated = restored_card_text(Some("k"), "Waiting", |_| "Warten".to_owned());
        assert_eq!(translated.text, "Warten");
        let keyless = restored_card_text(None, "Waiting", |_| "never asked".to_owned());
        assert_eq!(keyless.text, "Waiting");
        assert_eq!(keyless.attribute, None);
    }

    #[test]
    fn an_extension_answer_is_read_by_property_as_the_old_page_reads_it() {
        let refused = read_extend_result(&json!({"code": "extends_limit_reached"}));
        assert!(!refused.success);
        assert_eq!(refused.code.as_deref(), Some(ExtendResult::LIMIT_REACHED));

        let accepted = read_extend_result(&json!({
            "success": 1,
            "new_remaining_time": 59.9,
            "new_auto_resubmit_timeout": 120,
            "extends_used": "many",
        }));
        assert!(accepted.success, "any truthy value is a success");
        assert_eq!(accepted.new_remaining_time, Some(59));
        assert_eq!(accepted.new_auto_resubmit_timeout, Some(120));

        for body in [json!(null), json!("text"), json!([1]), json!(5)] {
            let nothing = read_extend_result(&body);
            assert!(!nothing.success, "{body}");
            assert_eq!(nothing.code, None, "{body}");
        }
        let odd = read_extend_result(&json!({"success": true, "new_remaining_time": "60"}));
        assert_eq!(odd.new_remaining_time, None, "a text is not a time");
    }

    #[test]
    fn the_closed_icon_is_one_svg_with_the_white_space_of_the_old_page() {
        assert!(CLOSED_ICON_HTML.starts_with("\n      <svg"));
        assert!(CLOSED_ICON_HTML.ends_with("</svg>\n    "));
        assert_eq!(
            CLOSED_ICON_HTML
                .matches("var(--success-500, #22c55e)")
                .count(),
            2
        );
    }
}
