//! `GET /apidocs` and `GET /apidocs/`: the page that says the API docs are not available.
//!
//! The Python release mounted the interactive Swagger UI (`flasgger`) only when
//! `AI_AGENT_ENABLE_SWAGGER` was on, and otherwise answered both paths with one fixed page. This
//! server has no live documentation. With the switch on or off it answers with one fixed page
//! (decision `swagger-live-open`). The text of the page changed at the cutover: it no longer tells
//! the reader to set a variable that does nothing (decision `cutover-apidocs-text`).

use axum::Router;
use axum::http::StatusCode;
use axum::response::Response;

use super::get;
use crate::pycompat::strip;
use crate::web::errors;
use crate::web::limiter::Policy;
use crate::web::state::AppState;

/// The variable that turns the viewer on.
pub const SWITCH_ENV: &str = "AI_AGENT_ENABLE_SWAGGER";

/// `_SWAGGER_DISABLED_FALLBACK_HTML` with the address of the project filled in.
const PAGE: &str = include_str!("apidocs.html");

pub fn routes() -> Router<AppState> {
    // Python reads the switch once, when the Web UI starts. So does this check.
    let raw = std::env::var_os(SWITCH_ENV)
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_default();
    if swagger_enabled(&raw) {
        tracing::warn!(
            "{SWITCH_ENV} is on, but this server has no live API documentation: /apidocs shows the page that says the docs are off"
        );
    }
    Router::new()
        .route("/apidocs", get(apidocs, Policy::Default))
        .route("/apidocs/", get(apidocs, Policy::Default))
}

/// `_is_swagger_enabled_via_env`: `1`, `true`, `yes` and `on` turn the viewer on, in any case and
/// with white space around. Every other value, including an empty one, leaves it off.
pub fn swagger_enabled(raw: &str) -> bool {
    matches!(
        strip(raw).to_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

/// The page, as `text/html; charset=utf-8`.
pub fn page() -> &'static str {
    PAGE
}

async fn apidocs() -> Response {
    errors::html(StatusCode::OK, PAGE.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_switch_reads_four_words_in_any_case_with_white_space_around() {
        let cases = [
            ("1", true),
            ("true", true),
            ("yes", true),
            ("on", true),
            ("  TRUE\t", true),
            ("Yes", true),
            ("ON\n", true),
            ("", false),
            ("0", false),
            ("false", false),
            ("no", false),
            ("off", false),
            ("2", false),
            ("onn", false),
            ("t r u e", false),
            ("\u{a0}on\u{a0}", true),
        ];
        for (raw, want) in cases {
            assert_eq!(swagger_enabled(raw), want, "{raw:?}");
        }
    }

    #[test]
    fn the_page_says_the_docs_are_not_available_and_names_no_switch() {
        assert!(PAGE.starts_with("<!DOCTYPE html>\n<html lang=\"en\">"));
        assert!(PAGE.ends_with("</body></html>\n"));
        assert!(PAGE.contains("<h1>API docs are not available</h1>"));
        assert!(
            PAGE.contains("https://github.com/XIADENGMA/ai-intervention-agent/tree/main/contract")
        );
        assert!(!PAGE.contains("{github_url}"));
        // The Python page told the reader to set a variable and named a Python import. Neither
        // does anything in this server.
        assert!(!PAGE.contains(SWITCH_ENV));
        assert!(!PAGE.contains("flasgger"));
    }
}
