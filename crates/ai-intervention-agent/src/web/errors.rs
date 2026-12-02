//! The answers of the request layer when something is refused or missing: JSON in the shape of
//! Flask's `jsonify`, the HTML pages of Werkzeug, and the error handlers of `web_ui.py`.

use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};

use super::accept::best_mimetype;
use super::json::flask_json;
use super::pages::{ErrorPage, html_escape, render_not_found};

/// An HTML answer. Flask gives a string body `text/html; charset=utf-8`.
pub fn html(status: StatusCode, body: String) -> Response {
    let mut response = (status, body).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    response
}

/// `jsonify(value)`: sorted keys, compact, ASCII, one line break at the end.
pub fn json(status: StatusCode, value: &Value) -> Response {
    json_text(status, flask_json(value))
}

/// A JSON answer whose text is made by the caller, as `Response(json.dumps(...), mimetype=...)`.
pub fn json_text(status: StatusCode, body: String) -> Response {
    let mut response = (status, body).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    response
}

/// The Werkzeug page of an HTTP error, with `description` in place of the standard text.
pub fn error_page(page: ErrorPage, description: Option<&str>) -> Response {
    html(
        StatusCode::from_u16(page.status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
        page.body(description),
    )
}

/// Werkzeug's `redirect(location, 308)`: the page names the target and `Location` carries it.
pub fn permanent_redirect(location: &str) -> Response {
    let escaped = html_escape(location);
    let mut response = html(
        StatusCode::PERMANENT_REDIRECT,
        format!(
            "<!doctype html>\n<html lang=en>\n<title>Redirecting...</title>\n<h1>Redirecting...</h1>\n\
             <p>You should be redirected automatically to the target URL: \
             <a href=\"{escaped}\">{escaped}</a>. If not, click the link.\n"
        ),
    );
    if let Ok(value) = HeaderValue::from_bytes(location.as_bytes()) {
        response.headers_mut().insert(header::LOCATION, value);
    }
    response
}

/// `InternalServerError`: what Flask answers when a view fails.
pub fn internal_server_error() -> Response {
    error_page(ErrorPage::InternalServerError, None)
}

/// `wants_json_error`: API paths and clients that ask for JSON get a JSON error body, the rest
/// get a page. 404 and 405 share the rule.
pub fn wants_json_error(path: &str, accept: Option<&str>) -> bool {
    let best = best_mimetype(accept).unwrap_or_default();
    path.starts_with("/api/") || path.starts_with("/metrics") || best.contains("json")
}

/// `handle_404`.
pub fn not_found(path: &str, accept: Option<&str>, csp_nonce: &str) -> Response {
    if wants_json_error(path, accept) {
        return json(
            StatusCode::NOT_FOUND,
            &json!({ "success": false, "error": "not_found" }),
        );
    }
    html(StatusCode::NOT_FOUND, render_not_found(path, csp_nonce))
}

/// `handle_405`. `allowed` lists every method of the route.
pub fn method_not_allowed(path: &str, accept: Option<&str>, allowed: &[String]) -> Response {
    let mut response = if wants_json_error(path, accept) {
        json(
            StatusCode::METHOD_NOT_ALLOWED,
            &json!({ "success": false, "error": "method_not_allowed" }),
        )
    } else {
        error_page(ErrorPage::MethodNotAllowed, None)
    };
    if !allowed.is_empty()
        && let Ok(value) = HeaderValue::from_str(&allowed.join(", "))
    {
        response.headers_mut().insert(header::ALLOW, value);
    }
    response
}

/// `AIAgentError` of the Python code, as the web layer answers it: the status follows the code,
/// the body names the message and the code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentError {
    pub message: String,
    pub code: Option<String>,
}

impl AgentError {
    pub fn new(message: impl Into<String>, code: Option<&str>) -> Self {
        Self {
            message: message.into(),
            code: code.map(str::to_owned),
        }
    }

    fn status(&self) -> StatusCode {
        match self.code.as_deref() {
            Some("not_found") => StatusCode::NOT_FOUND,
            Some("validation") => StatusCode::BAD_REQUEST,
            Some("timeout") => StatusCode::GATEWAY_TIMEOUT,
            _ => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

impl IntoResponse for AgentError {
    fn into_response(self) -> Response {
        let mut body = json!({ "success": false, "error": self.message });
        if let Some(code) = self.code.as_deref().filter(|c| !c.is_empty()) {
            body["code"] = json!(code);
        }
        tracing::warn!(code = ?self.code, "AIAgentError: {}", self.message);
        json(self.status(), &body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body_of(response: Response) -> String {
        let bytes = futures_util::FutureExt::now_or_never(axum::body::to_bytes(
            response.into_body(),
            1 << 20,
        ))
        .expect("ready")
        .expect("bytes");
        String::from_utf8(bytes.to_vec()).expect("utf-8")
    }

    #[test]
    fn json_errors_go_to_api_paths_and_to_clients_that_ask() {
        assert!(wants_json_error("/api/x", None));
        assert!(wants_json_error("/metrics", None));
        assert!(wants_json_error("/metricsx", None));
        assert!(wants_json_error("/page", Some("application/json")));
        assert!(wants_json_error(
            "/page",
            Some("text/html;q=0.5, application/json")
        ));
        assert!(!wants_json_error("/page", Some("text/html")));
        assert!(!wants_json_error("/page", None));
    }

    #[test]
    fn a_missing_page_is_html_and_a_missing_api_route_is_json() {
        let page = not_found("/nope", Some("text/html"), "N");
        assert_eq!(page.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            page.headers()
                .get(header::CONTENT_TYPE)
                .map(|v| v.as_bytes()),
            Some(&b"text/html; charset=utf-8"[..])
        );
        let api = not_found("/api/nope", None, "N");
        assert_eq!(
            body_of(api),
            "{\"error\":\"not_found\",\"success\":false}\n"
        );
    }

    #[test]
    fn a_wrong_method_lists_the_allowed_ones() {
        let allowed = vec!["GET".to_owned(), "HEAD".to_owned(), "OPTIONS".to_owned()];
        let response = method_not_allowed("/api/x", None, &allowed);
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(
            response.headers().get(header::ALLOW).map(|v| v.as_bytes()),
            Some(&b"GET, HEAD, OPTIONS"[..])
        );
        let page = method_not_allowed("/page", Some("text/html"), &allowed);
        assert!(body_of(page).contains("<title>405 Method Not Allowed</title>"));
    }

    #[test]
    fn an_agent_error_maps_its_code_to_a_status() {
        let status = |code: Option<&str>| AgentError::new("m", code).into_response().status();
        assert_eq!(status(Some("not_found")), StatusCode::NOT_FOUND);
        assert_eq!(status(Some("validation")), StatusCode::BAD_REQUEST);
        assert_eq!(status(Some("timeout")), StatusCode::GATEWAY_TIMEOUT);
        assert_eq!(status(Some("other")), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(status(None), StatusCode::INTERNAL_SERVER_ERROR);
        let body = body_of(AgentError::new("boom", Some("validation")).into_response());
        assert_eq!(
            body,
            "{\"code\":\"validation\",\"error\":\"boom\",\"success\":false}\n"
        );
        let plain = body_of(AgentError::new("boom", Some("")).into_response());
        assert_eq!(plain, "{\"error\":\"boom\",\"success\":false}\n");
    }
}
