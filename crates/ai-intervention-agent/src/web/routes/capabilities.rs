//! `GET /api/capabilities`: the protocol version, the features the server declares and the build.
//!
//! The page asks early, to learn whether it must run in a compatibility mode and which entries
//! of the interface to show. `protocol.py` holds the pure part, which is here too.

use axum::Router;
use axum::http::StatusCode;
use axum::response::Response;
use serde_json::{Map, Value, json};

use super::get;
use super::health::VERSION;
use crate::web::errors;
use crate::web::limiter::Policy;
use crate::web::state::AppState;

/// `PROTOCOL_VERSION`: the semantic version of the talk between the page and the server. A client
/// that reads a major version above the one it knows should ask for an upgrade.
pub const PROTOCOL_VERSION: &str = "1.0.0";

/// The variable whose value is the build id. Without it the build id is empty.
pub const BUILD_ID_ENV: &str = "AIIA_BUILD_ID";

/// The features that every server declares.
const BASE_FEATURES: [&str; 5] = [
    "sse",
    "polling",
    "multi_task",
    "capabilities_endpoint",
    "clock",
];

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/capabilities", get(capabilities, Policy::Default))
}

/// `get_capabilities`: what the server declares. A feature of `extra_features` replaces one of the
/// same name. An empty version reads as `unknown`, and no build id as the empty text.
pub fn get_capabilities(
    server_version: &str,
    build_id: Option<&str>,
    extra_features: Option<&Map<String, Value>>,
) -> Value {
    let mut features: Map<String, Value> = BASE_FEATURES
        .iter()
        .map(|name| ((*name).to_owned(), Value::Bool(true)))
        .collect();
    for (name, value) in extra_features.into_iter().flatten() {
        features.insert(name.clone(), value.clone());
    }
    json!({
        "protocol_version": PROTOCOL_VERSION,
        "server_version": if server_version.is_empty() { "unknown" } else { server_version },
        "build_id": build_id.unwrap_or_default(),
        "features": features,
    })
}

/// The build id as the environment holds it now. A value that is not UTF-8 loses the bytes that
/// are not, where Python would keep them as lone surrogates and write them as `\udcXX`.
fn build_id_from_env() -> String {
    std::env::var_os(BUILD_ID_ENV)
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_default()
}

async fn capabilities() -> Response {
    let build_id = build_id_from_env();
    errors::json(
        StatusCode::OK,
        &get_capabilities(VERSION, Some(&build_id), None),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn features_of(caps: &Value) -> Vec<(String, Value)> {
        caps["features"]
            .as_object()
            .expect("features is an object")
            .iter()
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect()
    }

    #[test]
    fn the_base_has_five_features_all_on() {
        let caps = get_capabilities("1.2.3", None, None);
        assert_eq!(caps["protocol_version"], "1.0.0");
        assert_eq!(caps["server_version"], "1.2.3");
        assert_eq!(caps["build_id"], "");
        let mut names: Vec<String> = features_of(&caps).into_iter().map(|(n, _)| n).collect();
        names.sort();
        assert_eq!(
            names,
            [
                "capabilities_endpoint",
                "clock",
                "multi_task",
                "polling",
                "sse"
            ]
        );
        assert!(features_of(&caps).iter().all(|(_, v)| *v == json!(true)));
    }

    #[test]
    fn an_empty_version_reads_as_unknown_and_a_build_id_passes_through() {
        let caps = get_capabilities("", Some("abc1234"), None);
        assert_eq!(caps["server_version"], "unknown");
        assert_eq!(caps["build_id"], "abc1234");
    }

    #[test]
    fn extra_features_join_and_may_override() {
        let mut extra = Map::new();
        extra.insert("experiment_x".to_owned(), json!(true));
        extra.insert("sse".to_owned(), json!(false));
        let caps = get_capabilities("1.0.0", None, Some(&extra));
        assert_eq!(caps["features"]["experiment_x"], json!(true));
        assert_eq!(caps["features"]["sse"], json!(false));
        assert_eq!(caps["features"]["polling"], json!(true));
    }
}
