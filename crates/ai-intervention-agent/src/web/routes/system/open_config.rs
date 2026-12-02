//! `POST /api/system/open-config-file` and `GET /api/system/open-config-file/info`.
//!
//! The button in the settings panel opens the config file in an editor on this computer. Only
//! a visitor on this computer, or one with the API token, may press it. The file is one of two:
//! the file that the config manager uses, or the default template. A path in the body must
//! name one of them. The editor is started detached, and the route does not wait for it.
//!
//! The rules are in `web::system_host`. The functions here run them in order, as Python's
//! `open_config_file` does, and turn each refusal into its answer.

use std::path::Path;

use axum::Router;
use axum::extract::{Extension, FromRequest, Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::post;
use serde_json::{Map, Value, json};

use super::host_reply::{crashed, failure, success};
use crate::config::paths::path_exists;
use crate::config::pyrepr::py_truthy;
use crate::web::body::OptionalJsonObject;
use crate::web::environ::RequestFacts;
use crate::web::errors;
use crate::web::limiter::{Policy, limited};
use crate::web::routes::get;
use crate::web::state::AppState;
use crate::web::system_host::allowed::resolve_allowed_paths;
use crate::web::system_host::editor::{detect_default_editor, plan_launch, system_open_command};
use crate::web::system_host::gate::is_authorized;
use crate::web::system_host::{HostServices, LaunchError, Services, pathlib};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/system/open-config-file",
            limited(post(open_config_file), Policy::Per("20 per minute")),
        )
        .route(
            "/api/system/open-config-file/info",
            get(open_config_file_info, Policy::Exempt),
        )
}

/// Why the file was not opened.
#[derive(Debug)]
enum Refusal {
    /// An answer with a fixed message.
    Answer(StatusCode, String),
    /// An exception that no `except` of the Python view catches. Flask answers with its
    /// generic 500 page.
    Uncaught,
}

fn refuse(status: StatusCode, message: &str) -> Refusal {
    Refusal::Answer(status, message.to_owned())
}

/// `open_config_file`.
async fn open_config_file(
    State(state): State<AppState>,
    Extension(facts): Extension<RequestFacts>,
    Services(services): Services,
    request: Request,
) -> Response {
    if !is_authorized(&state, &facts) {
        tracing::warn!(
            "open-config-file refused an unauthorized request: client={:?}",
            facts.client_ip
        );
        return failure(
            StatusCode::FORBIDDEN,
            "Only loopback callers or requests with a valid API token \
             (Authorization: Bearer / X-API-Token) are allowed.",
        );
    }
    // The body is read after the check, as Python does: a visitor who is refused sends no body
    // that the server looks at.
    let OptionalJsonObject(payload) = match OptionalJsonObject::from_request(request, &state).await
    {
        Ok(body) => body,
        Err(response) => return response,
    };
    let config_file = state.config.path();
    let run =
        tokio::task::spawn_blocking(move || open(&services, config_file.as_deref(), &payload))
            .await;
    match run {
        Ok(Ok(body)) => success(&body),
        Ok(Err(Refusal::Answer(status, message))) => failure(status, &message),
        Ok(Err(Refusal::Uncaught)) => errors::internal_server_error(),
        Err(error) => crashed("open-config-file", &error),
    }
}

/// The steps of `open_config_file` after the check of the visitor and the read of the body.
fn open(
    services: &HostServices,
    config_file: Option<&Path>,
    payload: &Map<String, Value>,
) -> Result<Value, Refusal> {
    let cwd = services.working_directory();
    let machine = services.machine(cwd.as_deref());
    let template = (services.template)();
    let allowed = resolve_allowed_paths(&machine, config_file, template.as_deref());
    let Some(primary) = allowed.first() else {
        return Err(refuse(
            StatusCode::BAD_REQUEST,
            "Server has no resolvable config file path.",
        ));
    };

    // `if requested_raw:` takes `""`, `0`, `null` and `[]` as no path.
    let target = match payload.get("path").filter(|raw| py_truthy(raw)) {
        None => primary.clone(),
        Some(Value::String(raw)) => {
            let Ok(candidate) =
                pathlib::expand_and_resolve(raw, machine.env, machine.platform, machine.cwd)
            else {
                return Err(refuse(
                    StatusCode::BAD_REQUEST,
                    "Cannot resolve the provided path.",
                ));
            };
            let listed = allowed
                .iter()
                .any(|known| pathlib::same_path(known, &candidate, machine.platform));
            if !listed {
                return Err(refuse(
                    StatusCode::FORBIDDEN,
                    "Provided path is not in the server-side allow-list of config files.",
                ));
            }
            candidate
        }
        Some(_) => {
            return Err(refuse(
                StatusCode::BAD_REQUEST,
                "`path` must be a string when provided.",
            ));
        }
    };

    match path_exists(Path::new(&target)) {
        Ok(true) => {}
        Ok(false) => {
            return Err(refuse(
                StatusCode::BAD_REQUEST,
                &format!("Config file does not exist: {target}"),
            ));
        }
        Err(error) => {
            // `Path.exists()` raises for an error that does not say "nothing is there".
            tracing::error!("open-config-file cannot examine {target}: {error}");
            return Err(Refusal::Uncaught);
        }
    }

    let Some(plan) = plan_launch(&machine, payload.get("editor"), &target) else {
        return Err(refuse(
            StatusCode::INTERNAL_SERVER_ERROR,
            "No editor found in PATH and no system default opener available.",
        ));
    };
    match services.launcher.launch(&plan.command) {
        Ok(()) => {}
        Err(LaunchError::NotFound(why)) => {
            tracing::error!("the editor did not start, the program is gone: {why}");
            return Err(refuse(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Editor command vanished between detection and exec.",
            ));
        }
        Err(LaunchError::Failed(why)) => {
            tracing::error!("the editor did not start: {why}");
            return Err(refuse(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to launch editor; check server logs for details.",
            ));
        }
    }
    tracing::info!("asked {:?} to open the config file: {target}", plan.editor);
    Ok(json!({ "success": true, "path": target, "editor": plan.editor }))
}

/// `open_config_file_info`.
async fn open_config_file_info(
    State(state): State<AppState>,
    Extension(facts): Extension<RequestFacts>,
    Services(services): Services,
) -> Response {
    if !is_authorized(&state, &facts) {
        return failure(
            StatusCode::FORBIDDEN,
            "Only loopback callers or requests with a valid API token are allowed.",
        );
    }
    let config_file = state.config.path();
    match tokio::task::spawn_blocking(move || info(&services, config_file.as_deref())).await {
        Ok(body) => success(&body),
        Err(error) => crashed("open-config-file/info", &error),
    }
}

/// The body of the info answer: which editor is found, whether the system can open a file, and
/// which files are allowed.
fn info(services: &HostServices, config_file: Option<&Path>) -> Value {
    let cwd = services.working_directory();
    let machine = services.machine(cwd.as_deref());
    let (editor_path, _extra) = detect_default_editor(&machine);
    let template = (services.template)();
    let allowed = resolve_allowed_paths(&machine, config_file, template.as_deref());
    let primary = allowed.first().map(String::as_str);
    let fallback = system_open_command(&machine, primary.unwrap_or("."));
    json!({
        "success": true,
        "editor": editor_path
            .as_deref()
            .map(|path| pathlib::name(path, machine.platform)),
        "editor_available": editor_path.is_some(),
        "system_fallback_available": fallback.is_some(),
        "allowed_paths": allowed,
        "primary_path": primary,
    })
}
