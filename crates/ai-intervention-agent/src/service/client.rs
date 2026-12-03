//! The checks that the service manager makes on the Web UI over HTTP.
//!
//! Is anything listening on the port, is the program that answers this Web UI, which release is
//! it, and does it hold a task. The answers decide whether the manager starts a Web UI, keeps the
//! one it found or replaces it. `update_web_content` is the old call that pushes a prompt to the
//! page.

use std::time::Duration;

use serde_json::{Value, json};
use tokio::net::TcpStream;

use crate::config::pyrepr::{py_str, py_truthy, py_type_name, repr_text};
use crate::mcp::options::validate_input_with_defaults;
use crate::mcp::urls::get_target_host;
use crate::mcp::web_client::{HttpError, HttpErrorKind, Reply, Target, WebClient};
use crate::pycompat::strip;

use super::MANAGER_LOGGER;
use super::error::ServiceError;
use super::version::{DEFAULT_KEPT, HealthNotes};

/// How long one connection attempt of the port check may take (`is_web_service_running`).
pub const PORT_CHECK_TIMEOUT: Duration = Duration::from_secs(2);

/// How long the manager waits for an answer to a check (`timeout=5` of the Python calls).
const CHECK_TIMEOUT: Duration = Duration::from_secs(5);

/// How many characters of a body a log line shows.
const PREVIEW_CHARS: usize = 80;

/// `is_web_service_running`: does anything accept a connection at the address?
///
/// `host` is the configured host. A wildcard listen address is replaced by `localhost`, which a
/// client can connect to. Every address that the name gives is tried, each for `timeout`.
pub async fn is_web_service_running(host: &str, port: i64, timeout: Duration) -> bool {
    let Ok(number) = u16::try_from(port) else {
        tracing::error!(target: MANAGER_LOGGER, "无效端口号: {port}");
        return false;
    };
    if number == 0 {
        tracing::error!(target: MANAGER_LOGGER, "无效端口号: {port}");
        return false;
    }
    let target_host = get_target_host(host);
    let addresses = match tokio::net::lookup_host((target_host, number)).await {
        Ok(addresses) => addresses,
        Err(error) => {
            tracing::error!(target: MANAGER_LOGGER, "主机名解析失败 {host}: {error}");
            return false;
        }
    };
    for address in addresses {
        if let Ok(Ok(_)) = tokio::time::timeout(timeout, TcpStream::connect(address)).await {
            tracing::debug!(target: MANAGER_LOGGER, "Web 服务运行中: {target_host}:{port}");
            return true;
        }
    }
    tracing::debug!(target: MANAGER_LOGGER, "Web 服务未运行: {target_host}:{port}");
    false
}

/// `_body_preview`: the first characters of a body, for a log line that helps a person to see
/// what holds the port.
pub fn body_preview(reply: &Reply) -> String {
    let text = reply.text();
    let text = strip(&text);
    if text.is_empty() {
        return "（空响应体）".to_owned();
    }
    let head: String = text.chars().take(PREVIEW_CHARS).collect();
    if text.chars().count() > PREVIEW_CHARS {
        repr_text(&format!("{head}…"))
    } else {
        repr_text(&head)
    }
}

/// `_reported_version`: the `version` of an `/api/health` answer, `null` when there is none.
pub fn reported_version(reply: &Reply) -> Value {
    match reply.json() {
        Some(Value::Object(body)) => body.get("version").cloned().unwrap_or(Value::Null),
        _ => Value::Null,
    }
}

/// `_others_still_use_web_ui`: does the answer to a release say that another process holds a
/// valid lease?
pub fn others_still_use_web_ui(answer: Option<&Value>) -> bool {
    match answer.and_then(|answer| answer.get("leases")) {
        // An integer, not a float and not a bool. A positive integer parses as unsigned.
        Some(Value::Number(count)) if !count.is_f64() => count.as_u64().is_some_and(|n| n > 0),
        _ => false,
    }
}

/// The tail of `_no_task_is_open`: does the body of `GET /api/tasks` say that the Web UI holds no
/// task at all? `None` when the body is not in the shape of this Web UI.
///
/// A task that is waiting, shown or just answered belongs to a person or to an MCP process that
/// has not picked up the answer yet. Only an empty list and four counts of zero mean that
/// stopping the Web UI takes nothing from anybody.
pub fn no_task_in(body: &Value) -> Option<bool> {
    let body = body.as_object()?;
    if body.get("success") != Some(&Value::Bool(true)) {
        return None;
    }
    let tasks = body.get("tasks")?.as_array()?;
    let stats = body.get("stats")?.as_object()?;
    let mut counts = Vec::with_capacity(4);
    for key in ["total", "pending", "active", "completed"] {
        // A count is an integer. A float, a bool or a missing key says that this is another
        // program, or another shape.
        let number = stats.get(key)?.as_number()?;
        if number.is_f64() {
            return None;
        }
        counts.push(number.as_i64() != Some(0));
    }
    Some(tasks.is_empty() && !counts.into_iter().any(|nonzero| nonzero) || true)
}

/// What is on the port now (`_web_ui_now`).
#[derive(Debug, Clone, PartialEq)]
pub enum WebUiNow {
    /// A Web UI answered `/api/health` with 200. The version it reports, or `null`.
    Up(Value),
    /// Nothing listens, or the connection was refused.
    Gone,
    /// It did not answer in a way that says either. A slow Web UI is not a Web UI that is gone.
    Error,
}

/// What the checks need besides the address: the client, the memory of the notes already written
/// and the version of this process.
#[derive(Clone, Copy)]
pub struct Checks<'a> {
    pub http: &'a WebClient,
    pub notes: &'a HealthNotes,
    pub own_version: &'a str,
}

impl Checks<'_> {
    /// `_is_this_web_ui`: is the answer to `GET /api/health` the one of this service, HTTP 200
    /// and a JSON object with `status` equal to `ok`?
    ///
    /// A status of 200 alone is not enough. A front end development server on port 8080 answers
    /// 200 and a page of HTML to any path, and it would pass for a Web UI that runs. Every
    /// version of this service answers `{"status": "ok"}`. With `warn_about_version`, a Web UI of
    /// another version is noted once.
    pub fn is_this_web_ui(&self, target: &Target, reply: &Reply, warn_about_version: bool) -> bool {
        if reply.status != 200 {
            return false;
        }
        let body = reply.json();
        let status_ok = body
            .as_ref()
            .and_then(|body| body.get("status"))
            .and_then(Value::as_str)
            == Some("ok");
        let Some(body) = body.filter(|body| body.is_object() && status_ok) else {
            self.notes.warn_once(
                &target.host,
                target.port,
                "not-this-web-ui",
                &format!(
                    "端口 {} 上有程序对 /api/health 回了 HTTP 200，但内容不是本服务的 {{\"status\": \"ok\"}}：{}；不把它当作 Web UI。请停掉占用该端口的程序，或者把 web_ui.port 换成别的端口",
                    target.port,
                    body_preview(reply)
                ),
            );
            return false;
        };
        if warn_about_version {
            self.warn_if_other_version(target, &body["version"], None);
        }
        true
    }

    /// `_warn_if_other_version`: say once that the Web UI on the port is of another version.
    /// `kept` says why it was not replaced.
    pub fn warn_if_other_version(&self, target: &Target, theirs: &Value, kept: Option<&str>) {
        self.notes.warn_if_other_version(
            &target.host,
            target.port,
            self.own_version,
            theirs,
            kept.unwrap_or(DEFAULT_KEPT),
        );
    }

    /// `health_check_service`: is the Web UI at the address healthy?
    pub async fn health_check_service(&self, target: &Target) -> bool {
        if !is_web_service_running(&target.host, target.port, PORT_CHECK_TIMEOUT).await {
            return false;
        }
        let reply = match self
            .http
            .get(target, "/api/health", Some(CHECK_TIMEOUT))
            .await
        {
            Ok(reply) => reply,
            Err(error) => {
                tracing::error!(target: MANAGER_LOGGER, "健康检查请求失败: {}", error.message);
                return false;
            }
        };
        let healthy = self.is_this_web_ui(target, &reply, true);
        if healthy {
            tracing::debug!(target: MANAGER_LOGGER, "服务健康检查通过");
        } else if reply.status != 200 {
            tracing::warn!(
                target: MANAGER_LOGGER,
                "服务健康检查失败，状态码: {}",
                reply.status
            );
        }
        healthy
    }

    /// `_no_task_is_open`: does the Web UI hold no task at all? `None` when it cannot be told.
    pub async fn no_task_is_open(&self, target: &Target) -> Option<bool> {
        let reply = self
            .http
            .get(target, "/api/tasks", Some(CHECK_TIMEOUT))
            .await
            .ok()?;
        if reply.status != 200 {
            return None;
        }
        no_task_in(&reply.json()?)
    }

    /// `_web_ui_now`: what is on the port now.
    ///
    /// Only a refused connection says that nothing listens. A timeout or an error status does
    /// not: the Web UI may be slow, and a slow Web UI must not be treated as one that is gone.
    pub async fn web_ui_now(&self, target: &Target) -> WebUiNow {
        if !is_web_service_running(&target.host, target.port, Duration::from_millis(500)).await {
            return WebUiNow::Gone;
        }
        match self
            .http
            .get(target, "/api/health", Some(CHECK_TIMEOUT))
            .await
        {
            Err(error) if error.kind == HttpErrorKind::Connect => WebUiNow::Gone,
            Err(_) => WebUiNow::Error,
            Ok(reply) if reply.status != 200 => WebUiNow::Error,
            Ok(reply) => WebUiNow::Up(reported_version(&reply)),
        }
    }
}

/// `text[:limit]` in characters.
fn head(text: &str, limit: usize) -> String {
    text.chars().take(limit).collect()
}

/// The `{err}` and the `: {msg}` of a refusal that carries `error` and `message`: the error, or
/// the default when it is empty, and the message with its colon when there is one.
fn error_and_message(result: &serde_json::Map<String, Value>, default: &str) -> (String, String) {
    let error = result.get("error").filter(|value| py_truthy(value));
    let message = result.get("message").filter(|value| py_truthy(value));
    (
        error.map_or_else(|| default.to_owned(), py_str),
        message.map_or_else(String::new, |value| format!(": {}", py_str(value))),
    )
}

/// `: ` and the first `limit` characters of a text that is not empty.
fn colon_and_head(text: &str, limit: usize) -> String {
    if text.is_empty() {
        String::new()
    } else {
        format!(": {}", head(text, limit))
    }
}

/// What a failed request of `update_web_content` becomes, and the line that it logs.
///
/// A timeout and a refused connection have a text of their own. Every other failure shows the
/// text of the error, which is the one of the HTTP library and differs from the one of `httpx`.
pub fn transport_failure(error: &HttpError, url: &str, target: &Target) -> ServiceError {
    match error.kind {
        HttpErrorKind::ConnectTimeout | HttpErrorKind::ReadTimeout => {
            tracing::error!(
                target: MANAGER_LOGGER,
                "更新内容超时 ({}秒)",
                target.timeout.as_secs()
            );
            ServiceError::timeout("timeout", "更新内容超时，请检查网络连接或稍后重试")
        }
        HttpErrorKind::Connect => {
            tracing::error!(target: MANAGER_LOGGER, "无法连接到 Web 服务: {url}");
            ServiceError::unavailable(
                "connection_refused",
                "无法连接到 Web UI 服务，请确认服务正在运行，并检查地址/端口（如 network_security.bind_interface、web_ui.port 或 VS Code 的 serverUrl 设置）。",
            )
        }
        HttpErrorKind::Protocol | HttpErrorKind::Other => {
            tracing::error!(
                target: MANAGER_LOGGER,
                "更新内容时网络请求失败: {}",
                error.message
            );
            ServiceError::connection("request_failed", format!("更新内容失败: {}", error.message))
        }
    }
}

/// `update_web_content`: `POST /api/update`, which changes the prompt that the page shows.
///
/// The prompt and the options are cleaned as a tool call cleans them. The Web UI answers 200 with
/// `{"status": "success"}` when it took the update. Every other answer is an error with a code.
pub async fn update_web_content(
    http: &WebClient,
    target: &Target,
    summary: &str,
    predefined_options: Option<&[Value]>,
    task_id: Option<&str>,
    auto_resubmit_timeout: i64,
) -> Result<(), ServiceError> {
    let cleaned =
        validate_input_with_defaults(&Value::String(summary.to_owned()), predefined_options)
            .map_err(|error| ServiceError::validation("bad_request", error.to_string()))?;
    let url = target.url("/api/update");
    let data = json!({
        "prompt": cleaned.message,
        "predefined_options": cleaned.options,
        "task_id": task_id,
        "auto_resubmit_timeout": auto_resubmit_timeout,
    });
    let task_text = task_id.unwrap_or("None");
    let prompt_len = cleaned.message.chars().count();
    let options_len = cleaned.options.len();
    tracing::debug!(
        target: MANAGER_LOGGER,
        "更新 Web 内容: {url} (task_id: {task_text}, prompt_len: {prompt_len}, options: {options_len})"
    );
    let reply = http
        .post_json(target, "/api/update", &data, Some(target.timeout))
        .await
        .map_err(|error| transport_failure(&error, &url, target))?;
    match reply.status {
        200 => {
            let Some(result) = reply.json() else {
                tracing::error!(target: MANAGER_LOGGER, "更新响应不是有效的 JSON 格式（200）");
                return Err(ServiceError::connection(
                    "invalid_json",
                    "更新内容失败：响应不是有效的 JSON",
                ));
            };
            let Value::Object(result) = result else {
                tracing::error!(
                    target: MANAGER_LOGGER,
                    "更新响应类型异常（200）: <class '{}'>",
                    py_type_name(&result)
                );
                return Err(ServiceError::connection(
                    "invalid_response",
                    "更新内容失败：响应格式异常",
                ));
            };
            if result.get("status").and_then(Value::as_str) != Some("success") {
                let (error, message) = error_and_message(&result, "unknown_error");
                let message_len = result
                    .get("message")
                    .filter(|value| py_truthy(value))
                    .map_or(0, |value| py_str(value).chars().count());
                tracing::error!(
                    target: MANAGER_LOGGER,
                    "更新响应 status!=success（200）: error={error} msg_len={message_len} task_id={task_text}"
                );
                return Err(ServiceError::connection(
                    "update_rejected",
                    format!("更新内容失败：{error}{message}"),
                ));
            }
            tracing::info!(
                target: MANAGER_LOGGER,
                "内容已更新 (task_id: {task_text}, prompt_len: {prompt_len}, options: {options_len})"
            );
            Ok(())
        }
        400 => {
            let text = reply.text();
            let err_text = strip(&text);
            if let Some(Value::Object(result)) = reply.json() {
                let (error, message) = error_and_message(&result, "bad_request");
                return Err(ServiceError::validation(
                    "bad_request",
                    format!("更新内容失败：请求参数不合法（{error}）{message}"),
                ));
            }
            let shown = head(err_text, 500);
            tracing::error!(target: MANAGER_LOGGER, "更新请求参数错误: {shown}");
            Err(ServiceError::validation(
                "bad_request",
                format!("更新内容失败：请求参数不合法: {shown}"),
            ))
        }
        429 => {
            let retry_after = strip(reply.retry_after.as_deref().unwrap_or(""));
            let text = reply.text();
            let err_text = strip(&text);
            tracing::warn!(
                target: MANAGER_LOGGER,
                "更新请求被限流（429） task_id={task_text} retry_after={}",
                if retry_after.is_empty() { "-" } else { retry_after }
            );
            let hint = if retry_after.is_empty() {
                String::new()
            } else {
                format!("（Retry-After={retry_after}）")
            };
            Err(ServiceError::connection(
                "rate_limited",
                format!(
                    "更新内容失败：请求被限流，请稍后重试{hint}{}",
                    colon_and_head(err_text, 200)
                ),
            ))
        }
        404 => {
            tracing::error!(target: MANAGER_LOGGER, "更新 API 端点不存在，可能服务未正确启动");
            Err(ServiceError::unavailable(
                "endpoint_not_found",
                "更新接口不可用（/api/update 未找到）。请确认 Web UI 服务已启动且版本匹配。",
            ))
        }
        status @ 500..=599 => {
            let text = reply.text();
            let err_text = strip(&text);
            tracing::error!(
                target: MANAGER_LOGGER,
                "更新内容失败（服务端错误）HTTP {status}"
            );
            Err(ServiceError::connection(
                "server_error",
                format!(
                    "更新内容失败：服务端错误（HTTP {status}）{}",
                    colon_and_head(err_text, 200)
                ),
            ))
        }
        status => {
            let text = reply.text();
            let err_text = strip(&text);
            tracing::error!(target: MANAGER_LOGGER, "更新内容失败，HTTP 状态码: {status}");
            Err(ServiceError::connection(
                "unexpected_status",
                format!(
                    "更新内容失败，状态码: {status}{}",
                    colon_and_head(err_text, 200)
                ),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(status: u16, body: &str) -> Reply {
        Reply {
            status,
            body: body.as_bytes().to_vec(),
            retry_after: None,
        }
    }

    #[test]
    fn a_preview_cuts_at_eighty_characters_and_quotes_the_text() {
        assert_eq!(body_preview(&reply(200, "")), "（空响应体）");
        assert_eq!(body_preview(&reply(200, " \n\t ")), "（空响应体）");
        assert_eq!(body_preview(&reply(200, "<html>")), "'<html>'");
        assert_eq!(body_preview(&reply(200, "it's")), "\"it's\"");
        let long = "x".repeat(81);
        assert_eq!(
            body_preview(&reply(200, &long)),
            format!("'{}…'", "x".repeat(80))
        );
        let exact = "中".repeat(80);
        assert_eq!(body_preview(&reply(200, &exact)), format!("'{exact}'"));
    }

    #[test]
    fn the_version_is_read_from_an_object_only() {
        assert_eq!(
            reported_version(&reply(200, r#"{"status":"ok","version":"1.9.2"}"#)),
            json!("1.9.2")
        );
        assert_eq!(
            reported_version(&reply(200, r#"{"status":"ok"}"#)),
            Value::Null
        );
        assert_eq!(reported_version(&reply(200, r#"["version"]"#)), Value::Null);
        assert_eq!(reported_version(&reply(200, "not json")), Value::Null);
        assert_eq!(reported_version(&reply(200, r#"{"version": 5}"#)), json!(5));
    }

    #[test]
    fn a_positive_count_of_leases_means_that_others_use_the_web_ui() {
        let answer = |leases: Value| json!({"status": "ok", "leases": leases});
        assert!(others_still_use_web_ui(Some(&answer(json!(1)))));
        assert!(others_still_use_web_ui(Some(&answer(json!(7)))));
        assert!(!others_still_use_web_ui(Some(&answer(json!(0)))));
        assert!(!others_still_use_web_ui(Some(&answer(json!(-1)))));
        assert!(!others_still_use_web_ui(Some(&answer(json!(true)))));
        assert!(!others_still_use_web_ui(Some(&answer(json!(1.0)))));
        assert!(!others_still_use_web_ui(Some(&answer(json!("1")))));
        assert!(!others_still_use_web_ui(Some(&json!({"status": "ok"}))));
        assert!(!others_still_use_web_ui(Some(&json!([1]))));
        assert!(!others_still_use_web_ui(None));
    }

    #[test]
    fn only_an_empty_list_with_four_zero_counts_is_idle() {
        let body =
            |tasks: Value, stats: Value| json!({"success": true, "tasks": tasks, "stats": stats});
        let zero = json!({"total": 0, "pending": 0, "active": 0, "completed": 0});
        assert_eq!(no_task_in(&body(json!([]), zero.clone())), Some(true));
        assert_eq!(
            no_task_in(&body(json!([{"task_id": "a"}]), zero)),
            Some(false)
        );
        let busy = json!({"total": 0, "pending": 0, "active": 1, "completed": 0});
        assert_eq!(no_task_in(&body(json!([]), busy)), Some(false));
        let float = json!({"total": 0.0, "pending": 0, "active": 0, "completed": 0});
        assert_eq!(no_task_in(&body(json!([]), float)), None);
        let flag = json!({"total": false, "pending": 0, "active": 0, "completed": 0});
        assert_eq!(no_task_in(&body(json!([]), flag)), None);
        let missing = json!({"total": 0, "pending": 0, "active": 0});
        assert_eq!(no_task_in(&body(json!([]), missing)), None);
        assert_eq!(
            no_task_in(&json!({"success": 1, "tasks": [], "stats": {}})),
            None
        );
        assert_eq!(no_task_in(&json!([])), None);
    }
}
