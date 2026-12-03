//! `POST /api/tasks`: a new question for the user.
//!
//! The body is a JSON object. Four older keys still work, and each one counts only when the
//! newer key is missing: `id` for `task_id`, `message` for `prompt`, `options` for
//! `predefined_options` and `timeout` for `auto_resubmit_timeout`.

use std::borrow::Cow;
use std::sync::Arc;

use axum::extract::{Extension, Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{MethodRouter, post};
use serde_json::{Map, Value, json};

use crate::config::network::validate_auto_resubmit_timeout;
use crate::constants::PLACEHOLDER_MAX_LENGTH;
use crate::mcp::options::{clean_predefined_options, normalize_option_default};
use crate::pycompat::strip;
use crate::tasks::{NewTask, TaskQueue};
use crate::web::countdown::{default_auto_resubmit_timeout, int_from_value};
use crate::web::environ::RequestFacts;
use crate::web::errors;
use crate::web::limiter::{Policy, limited};
use crate::web::routes::json_body::{GetJsonError, get_json, payload_too_large};
use crate::web::state::AppState;
use crate::web::task_view::{internal_error, task_id_unusable_reason};
use crate::web::uploads::prompt_images::parse_prompt_images;

pub(super) const PATH: &str = "/api/tasks";

const TIMEOUT_NOT_AN_INTEGER: &str = "auto_resubmit_timeout（或 timeout）必须是整数";

pub(super) fn route() -> MethodRouter<AppState> {
    limited(post(create_task), Policy::Per("60 per minute"))
}

/// A request that passed every check.
struct Accepted {
    task: NewTask,
    /// The length of the stripped placeholder, when it is over the limit and the queue cut it.
    placeholder_cut_from: Option<usize>,
}

/// What the work on the blocking pool found.
enum Created {
    Invalid(Cow<'static, str>),
    Refused,
    Added {
        task_id: String,
        rejected_images: usize,
        placeholder_cut_from: Option<usize>,
    },
}

/// `create_task`. The checks run in a fixed order and the first that fails answers `400`. The
/// answer to a task that the queue refuses is `409`, whether the queue is full, the id exists or
/// the prompt is too large.
async fn create_task(
    State(state): State<AppState>,
    Extension(facts): Extension<RequestFacts>,
    req: Request,
) -> Response {
    let data = match get_json(req.into_body(), &facts).await {
        Ok(Value::Object(data)) => data,
        Ok(_) => return bad_request("请求体必须是 JSON 对象，不能是数组或单个值"),
        Err(GetJsonError::TooLarge) => return payload_too_large(&state, &facts),
        Err(GetJsonError::Unreadable) => {
            return bad_request("请求体必须是合法的 JSON，并带上 Content-Type: application/json");
        }
    };
    let default_timeout = default_auto_resubmit_timeout(&state.config.snapshot());
    let queue = Arc::clone(&state.tasks);
    let created = tokio::task::spawn_blocking(move || create(&queue, &data, default_timeout)).await;
    match created {
        Ok(Created::Invalid(error)) => bad_request(&error),
        Ok(Created::Refused) => errors::json(
            StatusCode::CONFLICT,
            &json!({ "success": false, "error": "任务队列已满或任务ID重复" }),
        ),
        Ok(Created::Added {
            task_id,
            rejected_images,
            placeholder_cut_from,
        }) => {
            tracing::info!("task added through the API: {task_id}");
            if rejected_images > 0 {
                tracing::warn!(
                    "{rejected_images} prompt_images of task {task_id} are not usable (not an \
                     image, over a limit or bad base64), so their links answer 404"
                );
            }
            let mut body = json!({ "success": true, "task_id": task_id });
            if let Some(length) = placeholder_cut_from {
                body["placeholder_truncated"] = json!(true);
                body["placeholder_original_length"] = json!(length);
                body["placeholder_max_length"] = json!(PLACEHOLDER_MAX_LENGTH);
            }
            errors::json(StatusCode::OK, &body)
        }
        Err(error) => {
            tracing::error!("creating the task failed: {error}");
            internal_error()
        }
    }
}

fn bad_request(error: &str) -> Response {
    errors::json(
        StatusCode::BAD_REQUEST,
        &json!({ "success": false, "error": error }),
    )
}

/// The checks and the queue call, which write the snapshot file.
fn create(queue: &TaskQueue, data: &Map<String, Value>, default_timeout: i64) -> Created {
    let accepted = match accept(data, default_timeout) {
        Ok(accepted) => accepted,
        Err(error) => return Created::Invalid(error),
    };
    let task_id = accepted.task.task_id.clone();
    let rejected_images = accepted
        .task
        .prompt_images
        .iter()
        .filter(|image| image.is_none())
        .count();
    match queue.add_task(accepted.task) {
        Ok(()) => Created::Added {
            task_id,
            rejected_images,
            placeholder_cut_from: accepted.placeholder_cut_from,
        },
        Err(_) => {
            // One line for the three reasons, at the level of a conflict. The queue logs which
            // one it was.
            tracing::warn!("添加任务失败（任务队列已满或任务ID重复）: {task_id}");
            Created::Refused
        }
    }
}

/// `data.get(key, data.get(older))`: the older key counts only when the newer one is missing, and
/// a newer key that holds `null` stays `null`.
fn newer_or_older<'a>(data: &'a Map<String, Value>, key: &str, older: &str) -> Option<&'a Value> {
    data.get(key).or_else(|| data.get(older))
}

/// A string field, or `None` for a missing key and for any other type.
fn text_field(data: &Map<String, Value>, key: &str) -> Option<String> {
    data.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn accept(data: &Map<String, Value>, default_timeout: i64) -> Result<Accepted, Cow<'static, str>> {
    let task_id_raw = newer_or_older(data, "task_id", "id")
        .and_then(Value::as_str)
        .filter(|id| !strip(id).is_empty());
    let Some(task_id_raw) = task_id_raw else {
        return Err("缺少必要参数：task_id（或 id）".into());
    };
    let prompt = newer_or_older(data, "prompt", "message")
        .and_then(Value::as_str)
        .filter(|prompt| !prompt.is_empty());
    let Some(prompt) = prompt else {
        return Err("缺少必要参数：prompt（或 message）".into());
    };
    let task_id = strip(task_id_raw);
    if let Some(reason) = task_id_unusable_reason(task_id) {
        return Err(reason.to_string().into());
    }

    let labels = match newer_or_older(data, "predefined_options", "options") {
        None | Some(Value::Null) => None,
        Some(Value::Array(items)) => {
            let mut labels = Vec::with_capacity(items.len());
            for item in items {
                let Value::String(label) = item else {
                    return Err("predefined_options（或 options）元素必须是字符串".into());
                };
                labels.push(label.as_str());
            }
            Some(labels)
        }
        Some(_) => return Err("predefined_options（或 options）必须是数组".into()),
    };
    let mut defaults = match data.get("predefined_options_defaults") {
        None | Some(Value::Null) => None,
        Some(Value::Array(items)) => Some(items.iter().map(normalize_option_default).collect()),
        Some(_) => return Err("predefined_options_defaults 必须是布尔数组".into()),
    };
    let mut options = None;
    if let Some(labels) = labels {
        // The cleaning is the one of `interactive_feedback`. A blank option goes with its default,
        // so that the recommendations after it do not move forward.
        let given: &[bool] = defaults.as_deref().unwrap_or(&[]);
        let entries: Vec<Value> = labels
            .iter()
            .enumerate()
            .map(|(index, label)| {
                json!({ "label": label, "default": given.get(index).copied().unwrap_or(false) })
            })
            .collect();
        let (cleaned, cleaned_defaults) = clean_predefined_options(&entries);
        options = Some(cleaned);
        if defaults.is_some() {
            defaults = Some(cleaned_defaults);
        }
    }

    let timeout_explicit =
        data.contains_key("auto_resubmit_timeout") || data.contains_key("timeout");
    let timeout = if timeout_explicit {
        newer_or_older(data, "auto_resubmit_timeout", "timeout")
            .filter(|value| !value.is_boolean())
            .and_then(int_from_value)
            .ok_or(TIMEOUT_NOT_AN_INTEGER)?
    } else {
        default_timeout
    };

    let feedback_placeholder = text_field(data, "feedback_placeholder");
    let placeholder_cut_from = feedback_placeholder
        .as_deref()
        .map(|text| strip(text).chars().count())
        .filter(|length| *length > PLACEHOLDER_MAX_LENGTH);
    let null = Value::Null;
    let task = NewTask {
        task_id: task_id.to_owned(),
        prompt: prompt.to_owned(),
        predefined_options: options,
        predefined_options_defaults: defaults,
        auto_resubmit_timeout: validate_auto_resubmit_timeout(timeout),
        auto_resubmit_timeout_explicit: timeout_explicit,
        feedback_placeholder,
        header_label: text_field(data, "header_label"),
        loop_id: text_field(data, "loop_id"),
        loop_objective: text_field(data, "loop_objective"),
        loop_phase: text_field(data, "loop_phase"),
        success_criteria: text_field(data, "success_criteria"),
        iteration_label: text_field(data, "iteration_label"),
        prompt_images: parse_prompt_images(data.get("prompt_images").unwrap_or(&null)),
    };
    Ok(Accepted {
        task,
        placeholder_cut_from,
    })
}
