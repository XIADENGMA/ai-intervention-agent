//! `GET /api/tasks/<task_id>/images/<int:index>`: an image that the prompt links to.
//!
//! The MCP process sends the images with the task, and the prompt text links to them by position.

use axum::extract::{Extension, Path, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::MethodRouter;
use serde_json::json;

use crate::assets::mime::content_type;
use crate::pycompat::decimal_digit;
use crate::web::environ::RequestFacts;
use crate::web::errors;
use crate::web::limiter::Policy;
use crate::web::probe::Candidate;
use crate::web::routes::get_if;
use crate::web::state::AppState;

pub(super) const PATH: &str = "/api/tasks/{task_id}/images/{index}";

/// The most digits that `int()` converts. A longer text is a `ValueError` in Python.
const MAX_INDEX_DIGITS: usize = 4300;

pub(super) fn route() -> MethodRouter<AppState> {
    get_if(get_task_image, Policy::Per("300 per minute"), has_rule)
}

/// Whether Flask has a rule for the path: `<task_id>` takes one character or more, and
/// `<int:index>` takes digits. Without a rule the answer is the 404 of a path that does not
/// exist, with no rate-limit headers.
fn has_rule(candidate: &Candidate<'_>) -> bool {
    match (candidate.param("task_id"), candidate.param("index")) {
        (Some(task_id), Some(index)) => image_index(task_id, index).is_some(),
        _ => false,
    }
}

/// The image that the two path segments name, when Flask has a route for the path. A path that
/// has none is answered as a path that does not exist.
///
/// Werkzeug's `<task_id>` takes one character or more. The router of axum also takes the empty
/// segment of `/api/tasks//images/0`, so the check is here.
fn image_index(task_id: &str, segment: &str) -> Option<usize> {
    if task_id.is_empty() {
        return None;
    }
    int_converter(segment)
}

/// Werkzeug's `<int:index>`: one or more Unicode decimal digits that `int()` accepts. A number
/// too big for `usize` saturates, because no task holds that many images.
fn int_converter(segment: &str) -> Option<usize> {
    let mut index: usize = 0;
    let mut digits = 0;
    for c in segment.chars() {
        let digit = decimal_digit(c)?;
        digits += 1;
        if digits > MAX_INDEX_DIGITS {
            return None;
        }
        index = index.saturating_mul(10).saturating_add(usize::from(digit));
    }
    (digits > 0).then_some(index)
}

/// `get_task_image`. The view has no `try` block: a failure ends in the generic 500 page.
async fn get_task_image(
    State(state): State<AppState>,
    Extension(facts): Extension<RequestFacts>,
    Path((task_id, index)): Path<(String, String)>,
) -> Response {
    let Some(index) = image_index(&task_id, &index) else {
        let view = &facts.view;
        return errors::not_found(&view.path, view.header("accept"), &facts.csp_nonce);
    };
    let task = state.tasks.get_task(&task_id);
    let Some(image) = task
        .as_ref()
        .and_then(|task| task.prompt_images.get(index))
        .and_then(Option::as_ref)
    else {
        return errors::json(
            StatusCode::NOT_FOUND,
            &json!({ "success": false, "error": "图片不存在" }),
        );
    };
    let Ok(mimetype) = HeaderValue::from_str(&content_type(&image.mime_type)) else {
        return errors::internal_server_error();
    };
    let mut response = (StatusCode::OK, image.data.clone()).into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, mimetype);
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=3600"),
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("inline"),
    );
    response
}
