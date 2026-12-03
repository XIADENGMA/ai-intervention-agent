//! `POST /api/submit`: an answer, from the single-task page or from a client that names a task.
//!
//! A request that has files or form fields is read as a form. Any other body must be a JSON
//! object with `task_id`, `feedback_text` (`user_input` is the older name), `selected_options` and
//! `images`. A request without `task_id` answers the active task, if there is one.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Extension, FromRequest, Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{MethodRouter, post};
use serde_json::{Map, Value, json};

use crate::pycompat::strip;
use crate::tasks::TaskQueue;
use crate::web::answers::{
    no_answer_response, refused_answer_response, request_lang, request_text,
    sanitize_selected_options, selected_options_from_form,
};
use crate::web::body::{
    RequiredJsonObject, fields_that_are_not_text, invalid_value_response, normalize_line_breaks,
};
use crate::web::environ::RequestFacts;
use crate::web::errors;
use crate::web::limiter::{Policy, limited};
use crate::web::single_task::FeedbackResult;
use crate::web::state::AppState;
use crate::web::uploads::extract::{UploadedImage, extract_uploaded_images};
use crate::web::uploads::form::{Files, FormConfig, NamelessField, ParsedForm};
use crate::web::uploads::reader::{FormBody, read_form};

pub(super) const PATH: &str = "/api/submit";

pub(super) fn route() -> MethodRouter<AppState> {
    limited(post(submit_feedback), Policy::Per("60 per minute"))
}

/// Where the images of the answer come from.
enum Images {
    /// The files of a form. The pictures are checked and encoded on the blocking pool.
    Uploaded(Files),
    /// The `images` of a JSON body, kept as they came and not checked.
    Given(Vec<Value>),
}

/// What the request says, before the task is looked up.
struct Submission {
    requested_task_id: String,
    text: String,
    options: Vec<String>,
    images: Images,
}

/// What the work on the blocking pool found.
enum Outcome {
    /// The answer is stored, and the page state may keep it.
    Taken(FeedbackResult),
    UnknownTask,
    /// The queue did not take the answer of this task.
    Refused(String),
    NamelessFile,
}

/// `submit_feedback`. The view has no `try`: a failure of Python ends in the generic 500 page.
async fn submit_feedback(
    State(state): State<AppState>,
    Extension(facts): Extension<RequestFacts>,
    req: Request,
) -> Response {
    let view = &facts.view;
    let body = req.into_body();
    let read = read_form(
        body,
        view.header("content-type"),
        view.content_length(),
        &FormConfig::WEB_UI,
    )
    .await;
    let submission = match read {
        Err(error) => {
            let lang = request_lang(&state, &facts);
            return error.into_response(&view.path, view.content_length(), lang);
        }
        Ok(FormBody::Form(form)) if !form.files.is_empty() || !form.form.is_empty() => {
            match holds_an_answer(&state, &facts, &form) {
                Ok(()) => from_form(form),
                Err(response) => return response,
            }
        }
        // A form with no field and no file is no form for this route: the body must be JSON, and
        // a form content type is not.
        Ok(FormBody::Form(_)) => match from_json(Body::empty(), &state, &facts).await {
            Ok(submission) => submission,
            Err(response) => return response,
        },
        Ok(FormBody::Other(body)) => match from_json(body, &state, &facts).await {
            Ok(submission) => submission,
            Err(response) => return response,
        },
    };

    let queue = Arc::clone(&state.tasks);
    let outcome = tokio::task::spawn_blocking(move || finish(&queue, submission)).await;
    match outcome {
        Ok(Outcome::Taken(answer)) => {
            let count = |key: &str| {
                answer
                    .get(key)
                    .and_then(Value::as_array)
                    .map_or(0, Vec::len)
            };
            let (options, images) = (count("selected_options"), count("images"));
            tracing::debug!("answer stored with {options} options and {images} images");
            state.single_task.record_answer(answer);
            errors::json(
                StatusCode::OK,
                &json!({
                    "status": "success",
                    "message": request_text(&state, &facts, "feedback.submitted"),
                    "persistent": true,
                    "clear_content": true,
                }),
            )
        }
        Ok(Outcome::UnknownTask) => errors::json(
            StatusCode::NOT_FOUND,
            &json!({ "success": false, "error": "任务不存在" }),
        ),
        Ok(Outcome::Refused(task_id)) => refused_answer_response(&state, &facts, &task_id),
        Ok(Outcome::NamelessFile) => errors::internal_server_error(),
        Err(error) => {
            tracing::error!("submitting an answer failed: {error}");
            errors::internal_server_error()
        }
    }
}

/// The `400` for a form that holds no answer, or the `500` for a part without a name.
fn holds_an_answer(
    state: &AppState,
    facts: &RequestFacts,
    form: &ParsedForm,
) -> Result<(), Response> {
    match form.holds_an_answer() {
        Ok(true) => Ok(()),
        Ok(false) => Err(no_answer_response(state, facts, None, form)),
        Err(NamelessField) => Err(errors::internal_server_error()),
    }
}

/// The fields of a form. The text is stripped, the options come from a JSON array in a string,
/// and the images are the files of the form.
fn from_form(form: ParsedForm) -> Submission {
    let field = |name: &str| form.form.get(name).map_or("", String::as_str);
    let requested_task_id = strip(field("task_id")).to_owned();
    let text = strip(&normalize_line_breaks(field("feedback_text"))).to_owned();
    let options = selected_options_from_form(
        form.form
            .get("selected_options")
            .map_or("[]", String::as_str),
    );
    Submission {
        requested_task_id,
        text,
        options,
        images: Images::Uploaded(form.files),
    }
}

/// The JSON object of the body. A field that is neither text nor `null` is refused by name.
async fn from_json(
    body: Body,
    state: &AppState,
    facts: &RequestFacts,
) -> Result<Submission, Response> {
    let mut rest = Request::new(body);
    rest.extensions_mut().insert(facts.clone());
    rest.extensions_mut().insert(state.clone());
    let RequiredJsonObject(data) = RequiredJsonObject::from_request(rest, &()).await?;
    let not_text = fields_that_are_not_text(&[
        ("task_id", data.get("task_id")),
        ("feedback_text", data.get("feedback_text")),
        ("user_input", data.get("user_input")),
    ]);
    if !not_text.is_empty() {
        tracing::warn!("the submission was refused because fields are not text: {not_text:?}");
        return Err(invalid_value_response(
            &not_text,
            request_lang(state, facts),
        ));
    }
    // `user_input` is the older name and counts only when `feedback_text` is missing or `null`. An
    // empty `feedback_text` is a value and stays.
    let text = match data.get("feedback_text") {
        None | Some(Value::Null) => data.get("user_input"),
        given => given,
    };
    let text = text.and_then(Value::as_str).unwrap_or("");
    let task_id = data.get("task_id").and_then(Value::as_str).unwrap_or("");
    let images = match data.get("images") {
        Some(Value::Array(items)) => items.clone(),
        _ => Vec::new(),
    };
    Ok(Submission {
        requested_task_id: strip(task_id).to_owned(),
        text: strip(&normalize_line_breaks(text)).to_owned(),
        options: sanitize_selected_options(data.get("selected_options").unwrap_or(&Value::Null)),
        images: Images::Given(images),
    })
}

/// Looks up the task, takes the images out of the form, and gives the answer to the queue. The
/// last call writes the snapshot file, and the images are checked and encoded, so all of it is
/// work for the blocking pool.
fn finish(queue: &TaskQueue, submission: Submission) -> Outcome {
    let Submission {
        requested_task_id,
        text,
        options,
        images,
    } = submission;
    let images: Vec<Value> = match images {
        Images::Given(images) => images,
        Images::Uploaded(files) => match extract_uploaded_images(&files, true) {
            Ok(images) => images.iter().map(UploadedImage::to_json).collect(),
            Err(NamelessField) => return Outcome::NamelessFile,
        },
    };
    let target = if requested_task_id.is_empty() {
        queue
            .get_active_task()
            .map(|task| task.task_id.clone())
            .unwrap_or_default()
    } else if queue.get_task(&requested_task_id).is_none() {
        tracing::warn!("the task of the submission does not exist: {requested_task_id}");
        return Outcome::UnknownTask;
    } else {
        requested_task_id
    };

    let mut answer: Map<String, Value> = Map::new();
    answer.insert("user_input".to_owned(), Value::String(text));
    answer.insert(
        "selected_options".to_owned(),
        Value::Array(options.into_iter().map(Value::String).collect()),
    );
    answer.insert("images".to_owned(), Value::Array(images));
    // The queue keeps its own copy. The page state keeps the other, for `GET /api/feedback`.
    if !target.is_empty() && queue.complete_task(&target, answer.clone()).is_err() {
        return Outcome::Refused(target);
    }
    Outcome::Taken(answer)
}
