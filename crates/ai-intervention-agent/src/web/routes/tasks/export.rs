//! `GET /api/tasks/export`: a snapshot of the queue as a JSON or Markdown file.
//!
//! The page has no button for it any more. The route stays for smoke tests, backups with `curl`
//! and monitoring.

use axum::extract::{Extension, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::MethodRouter;
use serde_json::{Value, json};

use crate::config::pyjson::dumps_indent2;
use crate::pycompat::{float_repr, rstrip, strip};
use crate::tasks::TaskCounts;
use crate::tasks::pydatetime::PyDateTime;
use crate::web::environ::RequestFacts;
use crate::web::errors;
use crate::web::limiter::Policy;
use crate::web::routes::get;
use crate::web::state::AppState;
use crate::web::task_view::{
    ExportedTask, Reading, markdown_code_span, markdown_fence, markdown_list_item,
    parse_bool_query, parse_since_iso, task_modified_since,
};

pub(super) const PATH: &str = "/api/tasks/export";

pub(super) fn route() -> MethodRouter<AppState> {
    get(export_tasks, Policy::Per("30 per minute"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    Json,
    Markdown,
}

/// `(request.args.get("format") or "json").lower().strip()`: an empty value counts as missing,
/// and a value of blanks does not. `None` is a format that the export does not know.
fn export_format(raw: Option<String>) -> Option<Format> {
    let raw = raw
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| "json".to_owned());
    match strip(&raw.to_lowercase()) {
        "json" => Some(Format::Json),
        "markdown" => Some(Format::Markdown),
        _ => None,
    }
}

fn bad_request(error: &str, message: &str) -> Response {
    errors::json(
        StatusCode::BAD_REQUEST,
        &json!({ "success": false, "error": error, "message": message }),
    )
}

/// `export_tasks`. Without `since` every task goes in. With it only the tasks that were created
/// or answered at that time or later go in, and the counts still cover the whole queue.
async fn export_tasks(
    State(state): State<AppState>,
    Extension(facts): Extension<RequestFacts>,
) -> Response {
    let view = &facts.view;
    let Some(format) = export_format(view.query_first("format")) else {
        return bad_request("unsupported_format", "format 必须是 json 或 markdown");
    };
    let include_images = parse_bool_query(view.query_first("include_images").as_deref(), true);
    let since = match parse_since_iso(view.query_first("since").as_deref()) {
        Ok(since) => since,
        Err(invalid) => return bad_request("invalid_since", &invalid.to_string()),
    };

    let (tasks, stats) = state.tasks.get_all_tasks_with_stats();
    let reading = Reading::take(state.clock.as_ref());
    let exported: Vec<ExportedTask> = tasks
        .iter()
        .filter(|task| {
            since
                .as_ref()
                .is_none_or(|since| task_modified_since(task, since))
        })
        .map(|task| ExportedTask::new(task, &reading, include_images))
        .collect();

    let exported_at = PyDateTime::now_utc(state.clock.as_ref());
    let exported_at_iso = exported_at.isoformat();
    let base_name = format!(
        "ai-intervention-agent-tasks-{}",
        exported_at.compact_stamp()
    );

    match format {
        Format::Json => {
            let payload = json!({
                "success": true,
                "schema_version": 1,
                "exported_at": exported_at_iso,
                "server_time": reading.server_time,
                "stats": stats,
                "include_images": include_images,
                "since": since.as_ref().map(PyDateTime::isoformat),
                "incremental": since.is_some(),
                "tasks": exported.iter().map(ExportedTask::to_value).collect::<Vec<_>>(),
            });
            let mut response = errors::json_text(StatusCode::OK, dumps_indent2(&payload));
            attach_name(&mut response, &base_name, "json");
            response
        }
        Format::Markdown => {
            let body = render_markdown(
                &exported_at_iso,
                reading.server_time,
                since.as_ref(),
                &stats,
                &exported,
            );
            let mut response = (StatusCode::OK, body).into_response();
            // Werkzeug adds the charset to a `text/*` mimetype by itself.
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/markdown; charset=utf-8"),
            );
            attach_name(&mut response, &base_name, "md");
            response
        }
    }
}

/// `Content-Disposition: attachment; filename="<base>.<extension>"`. The name holds only ASCII
/// letters, digits and dashes.
fn attach_name(response: &mut Response, base_name: &str, extension: &str) {
    let value = HeaderValue::from_str(&format!("attachment; filename=\"{base_name}.{extension}\""))
        .unwrap_or_else(|_| HeaderValue::from_static("attachment"));
    response
        .headers_mut()
        .insert(header::CONTENT_DISPOSITION, value);
}

/// The Markdown file. Every text that comes from a task goes in through a fence, a code span or a
/// list item that cannot be closed from inside, so a task cannot forge the structure.
fn render_markdown(
    exported_at: &str,
    server_time: f64,
    since: Option<&PyDateTime>,
    stats: &TaskCounts,
    tasks: &[ExportedTask],
) -> String {
    let mut lines = vec![
        "# AI Intervention Agent · Task Export".to_owned(),
        String::new(),
        format!("- Exported at: `{exported_at}`"),
        format!("- Server time: `{}`", float_repr(server_time)),
    ];
    if let Some(since) = since {
        lines.push(format!("- Filtered since: `{}`", since.isoformat()));
    }
    lines.push(format!(
        "- Stats: total={} pending={} active={} completed={}",
        stats.total, stats.pending, stats.active, stats.completed
    ));
    lines.push(String::new());
    lines.push("---".to_owned());
    lines.push(String::new());
    if tasks.is_empty() {
        lines.push("_(No tasks in queue.)_".to_owned());
    }
    for task in tasks {
        push_task(&mut lines, task);
    }
    format!("{}\n", rstrip(&lines.join("\n")))
}

fn push_task(lines: &mut Vec<String>, task: &ExportedTask) {
    // The dash after the id is U+2014, as in the Python file.
    lines.push(format!(
        "## Task {} \u{2014} `{}`",
        markdown_code_span(&task.task_id),
        task.status.as_str()
    ));
    lines.push(String::new());
    lines.push(format!("- Created: `{}`", task.created_at));
    if let Some(completed_at) = &task.completed_at {
        lines.push(format!("- Completed: `{completed_at}`"));
    }
    lines.push(format!(
        "- Remaining: `{}`s / Deadline epoch `{}` / Auto-reply `{}`s",
        task.remaining_time,
        float_repr(task.deadline),
        task.auto_resubmit_timeout
    ));
    lines.push(String::new());
    lines.push("### Prompt".to_owned());
    lines.push(String::new());
    let fence = markdown_fence(&task.prompt);
    lines.push(format!("{fence}markdown"));
    lines.push(task.prompt.clone());
    lines.push(fence);
    lines.push(String::new());
    if let Some(options) = task.predefined_options.as_ref().filter(|o| !o.is_empty()) {
        lines.push("### Predefined options".to_owned());
        lines.push(String::new());
        let defaults = task.predefined_options_defaults.as_deref().unwrap_or(&[]);
        for (index, option) in options.iter().enumerate() {
            let checked = defaults.get(index).copied().unwrap_or(false);
            lines.push(markdown_list_item(
                if checked { "[x]" } else { "[ ]" },
                option,
            ));
        }
        lines.push(String::new());
    }
    if let Some(result) = task.result.as_ref().filter(|r| !r.is_empty()) {
        lines.push("### Result (feedback)".to_owned());
        lines.push(String::new());
        let text = dumps_indent2(&Value::Object(result.clone()));
        let fence = markdown_fence(&text);
        lines.push(format!("{fence}json"));
        lines.push(text);
        lines.push(fence);
        lines.push(String::new());
    }
    lines.push("---".to_owned());
    lines.push(String::new());
}
