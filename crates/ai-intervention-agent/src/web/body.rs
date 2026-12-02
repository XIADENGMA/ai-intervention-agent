//! Request bodies: the size limits, the bounded JSON reader, the answers when a body is refused
//! and the small helpers that routes use on the values they read. Port of `_request_body.py` and
//! of the size settings in `web_ui.py`.
//!
//! A route reads its JSON body with [`RequiredJsonObject`] or [`OptionalJsonObject`], the two
//! entry points of Python (`require_json_object`, `optional_json_object`). Flask reads a body when
//! a route asks for it, so an oversize body is refused when the route reads it, not before. The
//! same holds here: the extractor runs inside the route.

use std::collections::BTreeSet;

use axum::body::Body;
use axum::extract::{FromRequest, Request};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use futures_util::StreamExt;
use serde_json::{Map, Value, json};

use crate::pycompat;

use super::environ::RequestFacts;
use super::errors;
use super::json::loads_bounded;
use super::messages::{detect_request_lang, message};
use super::pages::ErrorPage;
use super::state::AppState;

/// `MAX_TOTAL_UPLOAD_BYTES` of `_upload_helpers.py`: the budget for the files of one request.
pub const MAX_TOTAL_UPLOAD_BYTES: u64 = 100 * 1024 * 1024;

/// `MAX_CONTENT_LENGTH`: the whole request, with one megabyte for the text and the form framing.
pub const MAX_CONTENT_LENGTH: u64 = MAX_TOTAL_UPLOAD_BYTES + 1024 * 1024;

/// `MAX_TEXT_FIELD_BYTES`: one text field of a form, in bytes. More is a 413.
pub const MAX_TEXT_FIELD_BYTES: u64 = 500_000;

/// `MAX_FORM_MEMORY_SIZE`: Flask's name for the same limit. The page reads it for its counter.
pub const MAX_FORM_MEMORY_SIZE: u64 = MAX_TEXT_FIELD_BYTES;

/// `MAX_FORM_PARTS`: the number of fields in a multipart form that Flask accepts by default.
pub const MAX_FORM_PARTS: u32 = 1000;

/// `_format_byte_count`: `101 MB`, `488.3 KB` or `512 B`. No limit at all is `∞`.
pub fn format_byte_count(value: Option<u64>) -> String {
    let Some(value) = value else {
        return "∞".to_owned();
    };
    let (number, unit) = if value >= 1024 * 1024 {
        (value as f64 / (1024.0 * 1024.0), "MB")
    } else if value >= 1024 {
        (value as f64 / 1024.0, "KB")
    } else {
        return format!("{value} B");
    };
    let text = format!("{number:.1}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    format!("{text} {unit}")
}

/// `InvalidRequestBody`: the body is not what the route needs. The answer is a `400` with JSON.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidRequestBody {
    /// `invalid_json` or `invalid_body`.
    pub error: &'static str,
    pub message: String,
}

impl IntoResponse for InvalidRequestBody {
    fn into_response(self) -> Response {
        errors::json(
            StatusCode::BAD_REQUEST,
            &json!({ "status": "error", "error": self.error, "message": self.message }),
        )
    }
}

/// Why a body could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyError {
    /// The body is over `MAX_CONTENT_LENGTH`.
    TooLarge,
    /// The client went away before the body was complete.
    Disconnected,
}

/// `request.get_data()`: the whole body, or an error when it passes `MAX_CONTENT_LENGTH`. A
/// `Content-Length` over the limit is refused without reading anything.
pub async fn read_body(body: Body, content_length: Option<u64>) -> Result<Vec<u8>, BodyError> {
    if content_length.is_some_and(|length| length > MAX_CONTENT_LENGTH) {
        return Err(BodyError::TooLarge);
    }
    let mut stream = body.into_data_stream();
    let mut data: Vec<u8> = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| BodyError::Disconnected)?;
        if (data.len() + chunk.len()) as u64 > MAX_CONTENT_LENGTH {
            return Err(BodyError::TooLarge);
        }
        data.extend_from_slice(&chunk);
    }
    Ok(data)
}

/// `request.is_json`: the media type is `application/json` or `application/<x>+json`.
pub fn is_json_content_type(content_type: Option<&str>) -> bool {
    let media_type = content_type
        .map(|value| pycompat::strip(value.split(';').next().unwrap_or("")).to_lowercase())
        .unwrap_or_default();
    media_type == "application/json"
        || (media_type.starts_with("application/") && media_type.ends_with("+json"))
}

/// `request_too_large_response`: the answer to a `RequestEntityTooLarge`. Below `/api/` it is
/// JSON, elsewhere the page of Werkzeug.
///
/// A `Content-Length` over the limit can only mean the first of the three causes (the whole
/// request), so the message names the total limit alone. Otherwise all three limits are listed,
/// because a form with a long text or too many fields looks the same.
pub fn request_too_large_response(path: &str, content_length: Option<u64>, lang: &str) -> Response {
    if !path.starts_with("/api/") {
        return errors::error_page(ErrorPage::PayloadTooLarge, None);
    }
    let total = format_byte_count(Some(MAX_CONTENT_LENGTH));
    let text = if content_length.is_some_and(|length| length > MAX_CONTENT_LENGTH) {
        message("feedback.payloadTooLarge", lang, &[("limit", &total)])
    } else {
        message(
            "feedback.requestLimitsExceeded",
            lang,
            &[
                ("limit", &total),
                (
                    "field_limit",
                    &format_byte_count(Some(MAX_FORM_MEMORY_SIZE)),
                ),
                ("parts", &MAX_FORM_PARTS.to_string()),
            ],
        )
    };
    errors::json(
        StatusCode::PAYLOAD_TOO_LARGE,
        &json!({
            "success": false,
            "status": "error",
            "error": "payload_too_large",
            "message": text,
        }),
    )
}

/// `fields_that_are_not_text`: the names, in the order given, of the values that are present and
/// are not strings. A JSON `null` counts as absent, as `None` does in Python, and so does a key
/// that the body does not have.
pub fn fields_that_are_not_text(values: &[(&str, Option<&Value>)]) -> Vec<String> {
    values
        .iter()
        .filter(|(_, value)| value.is_some_and(|value| !value.is_null() && !value.is_string()))
        .map(|(name, _)| (*name).to_owned())
        .collect()
}

/// `normalize_line_breaks`: every CR LF and every lone CR becomes LF. The other line separators
/// of Unicode, the white space at the ends and every other character stay.
pub fn normalize_line_breaks(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// `invalid_value_response`: a `400` that names the fields whose values cannot be used, once each
/// and in sorted order. The message never repeats a value.
pub fn invalid_value_response(fields: &[String], lang: &str) -> Response {
    let named: Vec<&String> = fields.iter().collect::<BTreeSet<_>>().into_iter().collect();
    let joined = named
        .iter()
        .map(|name| name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    errors::json(
        StatusCode::BAD_REQUEST,
        &json!({
            "status": "error",
            "error": "invalid_value",
            "fields": named,
            "message": message("notify.invalidFieldValue", lang, &[("fields", &joined)]),
        }),
    )
}

/// The language of the answer: `Accept-Language`, then the setting of the page, then English.
pub fn request_lang(req: &Request) -> &'static str {
    let accept = req
        .extensions()
        .get::<RequestFacts>()
        .and_then(|facts| facts.view.header("accept-language"));
    let configured = req
        .extensions()
        .get::<AppState>()
        .map(|state| state.config.snapshot().web_ui.language.clone())
        .unwrap_or_else(|| "auto".to_owned());
    detect_request_lang(accept, &configured)
}

/// What a route needs to answer a body problem.
struct Incoming {
    path: String,
    content_length: Option<u64>,
    content_type: Option<String>,
    lang: &'static str,
    body: Body,
}

impl Incoming {
    fn new(req: Request) -> Self {
        let lang = request_lang(&req);
        let view = req
            .extensions()
            .get::<RequestFacts>()
            .map(|f| f.view.clone());
        let (path, content_length, content_type) = match &view {
            Some(view) => (
                view.path.clone(),
                view.content_length(),
                view.header("content-type").map(str::to_owned),
            ),
            None => (req.uri().path().to_owned(), None, None),
        };
        Self {
            path,
            content_length,
            content_type,
            lang,
            body: req.into_body(),
        }
    }

    fn too_large(&self) -> Response {
        request_too_large_response(&self.path, self.content_length, self.lang)
    }

    /// The body as a JSON value, or why not. `Err(Err(_))` is a `413`, `Err(Ok(()))` is a body
    /// that is no JSON.
    async fn json(self) -> Result<Value, Result<(), Response>> {
        if !is_json_content_type(self.content_type.as_deref()) {
            return Err(Ok(()));
        }
        let too_large = self.too_large();
        match read_body(self.body, self.content_length).await {
            Ok(bytes) => loads_bounded(&bytes).map_err(|_| Ok(())),
            Err(BodyError::TooLarge) => Err(Err(too_large)),
            Err(BodyError::Disconnected) => Err(Ok(())),
        }
    }
}

/// `require_json_object()`: the body must be a JSON object, sent as JSON. Anything else is a
/// `400` with `invalid_json` or `invalid_body`. A body that is too large stays a `413`.
#[derive(Debug, Clone, PartialEq)]
pub struct RequiredJsonObject(pub Map<String, Value>);

impl<S: Send + Sync> FromRequest<S> for RequiredJsonObject {
    type Rejection = Response;

    async fn from_request(req: Request, _state: &S) -> Result<Self, Response> {
        let lang = request_lang(&req);
        match Incoming::new(req).json().await {
            Ok(Value::Object(map)) => Ok(Self(map)),
            Ok(_) => Err(InvalidRequestBody {
                error: "invalid_body",
                message: message("feedback.bodyMustBeObject", lang, &[]),
            }
            .into_response()),
            Err(Err(too_large)) => Err(too_large),
            Err(Ok(())) => Err(InvalidRequestBody {
                error: "invalid_json",
                message: message("feedback.bodyMustBeJson", lang, &[]),
            }
            .into_response()),
        }
    }
}

/// `optional_json_object()`: the JSON object of the body, or an empty one when the body is
/// missing, is no JSON, or is no object. A body that is too large stays a `413`.
#[derive(Debug, Clone, PartialEq)]
pub struct OptionalJsonObject(pub Map<String, Value>);

impl<S: Send + Sync> FromRequest<S> for OptionalJsonObject {
    type Rejection = Response;

    async fn from_request(req: Request, _state: &S) -> Result<Self, Response> {
        match Incoming::new(req).json().await {
            Ok(Value::Object(map)) => Ok(Self(map)),
            Ok(_) | Err(Ok(())) => Ok(Self(Map::new())),
            Err(Err(too_large)) => Err(too_large),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_have_the_values_of_the_python_settings() {
        assert_eq!(MAX_CONTENT_LENGTH, 105_906_176);
        assert_eq!(MAX_FORM_MEMORY_SIZE, 500_000);
        assert_eq!(MAX_FORM_PARTS, 1000);
    }

    #[test]
    fn byte_counts_read_like_the_messages_of_python() {
        assert_eq!(format_byte_count(Some(MAX_CONTENT_LENGTH)), "101 MB");
        assert_eq!(format_byte_count(Some(500_000)), "488.3 KB");
        assert_eq!(format_byte_count(Some(512)), "512 B");
        assert_eq!(format_byte_count(Some(0)), "0 B");
        assert_eq!(format_byte_count(Some(1024)), "1 KB");
        assert_eq!(format_byte_count(None), "∞");
    }

    #[test]
    fn only_json_media_types_count() {
        assert!(is_json_content_type(Some("application/json")));
        assert!(is_json_content_type(Some(
            " Application/JSON ; charset=utf-8"
        )));
        assert!(is_json_content_type(Some("application/vnd.api+json")));
        assert!(!is_json_content_type(Some("text/json")));
        assert!(!is_json_content_type(Some(
            "application/x-www-form-urlencoded"
        )));
        assert!(!is_json_content_type(Some("application/+jsonx")));
        assert!(!is_json_content_type(None));
    }
}
