//! `POST /api/tasks/<task_id>/submit`: the answer of the user to one task.
//!
//! The body is a form, either urlencoded or multipart. `feedback_text` and `selected_options`
//! (a JSON array in a string) are the text fields, and a file in a field named `image_*` is a
//! picture. `auto_resubmit=1` marks an answer that the countdown sent for the user.

use std::sync::Arc;

use axum::extract::{Extension, Path, Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{MethodRouter, post};
use serde_json::{Value, json};

use crate::pycompat::strip;
use crate::tasks::{TaskQueue, TaskResult};
use crate::web::answers::{
    no_answer_response, refused_answer_response, request_lang, request_text,
};
use crate::web::body::normalize_line_breaks;
use crate::web::environ::RequestFacts;
use crate::web::errors;
use crate::web::json::loads_bounded_str;
use crate::web::limiter::{Policy, limited_if};
use crate::web::probe::Candidate;
use crate::web::state::AppState;
use crate::web::task_view::{internal_error, parse_bool_query};
use crate::web::uploads::extract::{UploadedImage, extract_uploaded_images};
use crate::web::uploads::form::{FormConfig, NamelessField, ParsedForm};
use crate::web::uploads::reader::{FormBody, read_form};

pub(super) const PATH: &str = "/api/tasks/{task_id}/submit";

pub(super) fn route() -> MethodRouter<AppState> {
    limited_if(
        post(submit_task_feedback),
        Policy::Per("60 per minute"),
        has_rule,
    )
}

/// Flask's `<task_id>` takes one character or more. The pattern of axum also takes the empty
/// segment of `/api/tasks//submit`.
fn has_rule(candidate: &Candidate<'_>) -> bool {
    candidate.param("task_id").is_some_and(|id| !id.is_empty())
}

fn bad_request(error: &str) -> Response {
    errors::json(
        StatusCode::BAD_REQUEST,
        &json!({ "success": false, "error": error }),
    )
}

/// The answer that the route stores.
struct Answer {
    text: String,
    options: Vec<String>,
    /// The countdown sent the answer for the user.
    from_countdown: bool,
}

/// What the work on the blocking pool found.
enum Stored {
    Taken { images: usize },
    Refused,
    NamelessFile,
}

/// `submit_task_feedback`. The task is looked up before the body is read, so a task that does not
/// exist is a `404` even for a body that is too large. The form is read once, and its `413` and
/// its `400` for a client that went away are the answers of the app.
async fn submit_task_feedback(
    State(state): State<AppState>,
    Extension(facts): Extension<RequestFacts>,
    Path(task_id): Path<String>,
    req: Request,
) -> Response {
    if state.tasks.get_task(&task_id).is_none() {
        return errors::json(
            StatusCode::NOT_FOUND,
            &json!({ "success": false, "error": "任务不存在" }),
        );
    }
    let view = &facts.view;
    let form = match read_form(
        req.into_body(),
        view.header("content-type"),
        view.content_length(),
        &FormConfig::WEB_UI,
    )
    .await
    {
        Ok(FormBody::Form(form)) => form,
        // Python shows an empty form for a body that is no form, so no answer is found in it.
        Ok(FormBody::Other(_)) => ParsedForm::default(),
        Err(error) => {
            let lang = request_lang(&state, &facts);
            return error.into_response(&view.path, view.content_length(), lang);
        }
    };
    match form.holds_an_answer() {
        Ok(true) => {}
        Ok(false) => return no_answer_response(&state, &facts, Some(&task_id), &form),
        Err(NamelessField) => return internal_error(),
    }

    let text = normalize_line_breaks(form.form.get("feedback_text").map_or("", String::as_str));
    let items = match loads_bounded_str(
        form.form
            .get("selected_options")
            .map_or("[]", String::as_str),
    ) {
        Ok(Value::Array(items)) => items,
        Ok(_) => return bad_request("selected_options 必须是 JSON 数组"),
        Err(_) => return bad_request("selected_options 必须是 JSON 数组字符串"),
    };
    let mut options: Vec<String> = Vec::with_capacity(items.len());
    for item in &items {
        let Value::String(option) = item else {
            return bad_request("selected_options 数组元素必须是字符串");
        };
        let option = strip(option);
        if !option.is_empty() {
            options.push(option.to_owned());
        }
    }
    let from_countdown =
        parse_bool_query(form.form.get("auto_resubmit").map(String::as_str), false);

    let logged = (text.chars().count(), options.len());
    let queue = Arc::clone(&state.tasks);
    let id = task_id.clone();
    let answer = Answer {
        text,
        options,
        from_countdown,
    };
    let stored = tokio::task::spawn_blocking(move || store(&queue, &id, &form, answer)).await;
    match stored {
        Ok(Stored::Taken { images }) => {
            tracing::info!(
                "answer of task {task_id} submitted | opts={} imgs={images} text_len={}",
                logged.1,
                logged.0
            );
            errors::json(
                StatusCode::OK,
                &json!({
                    "success": true,
                    "message": request_text(&state, &facts, "feedback.submitted"),
                }),
            )
        }
        Ok(Stored::Refused) => refused_answer_response(&state, &facts, &task_id),
        Ok(Stored::NamelessFile) => internal_error(),
        Err(error) => {
            tracing::error!("submitting the answer of task {task_id} failed: {error}");
            internal_error()
        }
    }
}

/// Takes the images out of the form and gives the answer to the queue. Both are work for the
/// blocking pool: the images are checked and encoded, and the queue writes its snapshot.
fn store(queue: &TaskQueue, task_id: &str, form: &ParsedForm, answer: Answer) -> Stored {
    let Ok(images) = extract_uploaded_images(&form.files, false) else {
        return Stored::NamelessFile;
    };
    // The countdown marks an answer that holds only its reminder text. The agent reads such an
    // answer as one that nobody gave.
    let from_countdown = answer.from_countdown
        && !strip(&answer.text).is_empty()
        && answer.options.is_empty()
        && images.is_empty();
    let mut result = TaskResult::new();
    result.insert("user_input".to_owned(), Value::String(answer.text));
    result.insert(
        "selected_options".to_owned(),
        Value::Array(answer.options.into_iter().map(Value::String).collect()),
    );
    if !images.is_empty() {
        result.insert(
            "images".to_owned(),
            Value::Array(images.iter().map(UploadedImage::to_json).collect()),
        );
    }
    if from_countdown {
        result.insert("auto_resubmit".to_owned(), Value::Bool(true));
    }
    if queue.complete_task(task_id, result).is_ok() {
        Stored::Taken {
            images: images.len(),
        }
    } else {
        Stored::Refused
    }
}
