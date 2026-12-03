//! The requests of the live updates, one function each, with the flags of the old page.
//!
//! Each function takes the `Http` service and gives the answer in the shape that the board or the
//! driver wants. A request that fails is a value, never a panic.

use aiia_types::page::{ConfigResponse, FeedbackPromptsResponse};
use aiia_types::{ExtendReason, ExtendRequest, ExtendResult, TaskDetailResponse, TasksResponse};
use aiia_ui_core::board::READ_TIMEOUT_MS;
use aiia_ui_core::js;
use aiia_ui_web::http::{AbortHandle, Http, HttpError, HttpRequest};

pub const TASKS_URL: &str = "/api/tasks";
pub const CONFIG_URL: &str = "/api/config";
pub const PROMPTS_URL: &str = "/api/get-feedback-prompts";

/// The time that `fetchWithTimeout(url, options, 10000)` gives a request (`app.js:23`).
pub const FETCH_TIMEOUT_MS: u32 = 10_000;

/// What a typing extension asks for: 60 more seconds (`multi_task.js:3376`).
pub const TYPING_EXTEND_SECONDS: i64 = 60;

/// How a read of the task list ended, before the driver adds the facts about the page.
#[derive(Debug, Clone, PartialEq)]
pub enum RawRead {
    /// The request was stopped, the network failed, the status was not a success, or the body
    /// was not JSON.
    Failed,
    /// The server answered 401.
    SignedOut,
    /// A body that is JSON.
    Body(Box<TasksResponse>),
}

/// The URL of one task: `/api/tasks/{id}`, the id as `encodeURIComponent` writes it.
pub fn task_url(task_id: &str) -> String {
    format!("{TASKS_URL}/{}", js::encode_uri_component(task_id))
}

/// `fetch("/api/tasks", { cache: "no-store", signal })` of `fetchAndApplyTasks`
/// (`multi_task.js:1721-1733`). The request stops after 6 s, the body included, or when `abort`
/// is called.
pub async fn read_tasks(http: &dyn Http, abort: &AbortHandle) -> RawRead {
    let request = HttpRequest::get(TASKS_URL)
        .with_no_store()
        .with_timeout(READ_TIMEOUT_MS)
        .with_abort(abort);
    match http.send(request).await {
        Err(_) => RawRead::Failed,
        Ok(response) if response.status == 401 => RawRead::SignedOut,
        Ok(response) if !response.ok() => RawRead::Failed,
        Ok(response) => match response.json::<TasksResponse>() {
            Ok(body) => RawRead::Body(Box::new(body)),
            Err(_) => RawRead::Failed,
        },
    }
}

/// `fetchWithTimeout("/api/tasks/{id}", undefined, 10000)` of `loadTaskDetails`
/// (`multi_task.js:2894-2899`). The status is not looked at: an error body of the server is JSON
/// too, and the board reads its `success`. `None` when no JSON came.
pub async fn read_details(http: &dyn Http, task_id: &str) -> Option<TaskDetailResponse> {
    let request = HttpRequest::get(task_url(task_id)).with_timeout(FETCH_TIMEOUT_MS);
    http.send(request).await.ok()?.json().ok()
}

/// `POST /api/tasks/{id}/extend` with 60 seconds and the reason `typing`
/// (`multi_task.js:3373-3379`). The answer is whether the status was a success and the JSON
/// body, which is `None` when the network failed or no JSON came. The old request has no
/// timeout, so this one has none either.
pub async fn post_typing_extend(http: &dyn Http, task_id: &str) -> (bool, Option<ExtendResult>) {
    let body = ExtendRequest {
        seconds: TYPING_EXTEND_SECONDS,
        reason: ExtendReason::Typing,
    };
    let url = format!("{}/extend", task_url(task_id));
    let Ok(request) = HttpRequest::post_json(url, &body) else {
        return (false, None);
    };
    match http.send(request).await {
        Err(_) => (false, None),
        Ok(response) => {
            let ok = response.ok();
            (ok, response.json::<ExtendResult>().ok())
        }
    }
}

/// `fetchWithTimeout("/api/get-feedback-prompts", { cache: "no-store" }, 10000)` of
/// `fetchFeedbackPromptsFresh` (`multi_task.js:810-815`). `None` when the request failed, the
/// status was not a success or no JSON came: the page keeps the prompts that it has.
pub async fn read_prompts(http: &dyn Http) -> Option<FeedbackPromptsResponse> {
    let request = HttpRequest::get(PROMPTS_URL)
        .with_no_store()
        .with_timeout(FETCH_TIMEOUT_MS);
    let response = http.send(request).await.ok()?;
    if !response.ok() {
        return None;
    }
    response.json().ok()
}

/// `fetchWithTimeout("/api/config", undefined, 10000)` of `loadConfig` (`app.js:1025-1026`). The
/// status is not looked at, as in the old page: the next step is the JSON.
pub async fn read_config(http: &dyn Http) -> Result<ConfigResponse, HttpError> {
    let request = HttpRequest::get(CONFIG_URL).with_timeout(FETCH_TIMEOUT_MS);
    http.send(request).await?.json()
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    use aiia_ui_web::http::{Body, Method, RoutedHttp, ScriptedHttp};

    use super::*;

    /// Run a future that needs no wake-up: the doubles answer at once.
    fn block_on<T>(future: impl Future<Output = T>) -> T {
        let mut future = pin!(future);
        let mut context = Context::from_waker(Waker::noop());
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => value,
            Poll::Pending => unreachable!("the double answered at once"),
        }
    }

    #[test]
    fn a_task_url_encodes_the_id_as_a_component() {
        assert_eq!(task_url("t1"), "/api/tasks/t1");
        assert_eq!(task_url("a b/c?d"), "/api/tasks/a%20b%2Fc%3Fd");
        assert_eq!(task_url("é"), "/api/tasks/%C3%A9");
    }

    #[test]
    fn the_list_read_asks_without_a_cache_and_with_the_timeout_of_six_seconds() {
        let http = ScriptedHttp::new();
        http.expect_get(TASKS_URL, 200, r#"{"success":true,"tasks":[]}"#);
        let abort = AbortHandle::new();
        let read = block_on(read_tasks(&http, &abort));
        assert!(matches!(read, RawRead::Body(body) if body.success));
        let requests = http.requests();
        assert_eq!(requests.len(), 1);
        assert!(requests[0].no_store);
        assert_eq!(requests[0].timeout_ms, Some(6000));
        assert!(requests[0].abort.is_some());
        assert!(requests[0].headers.is_empty());
    }

    #[test]
    fn the_list_read_maps_each_ending_to_one_of_three_results() {
        let abort = AbortHandle::new();
        let cases: [(u16, &str, RawRead); 6] = [
            (401, "{}", RawRead::SignedOut),
            (401, "not json", RawRead::SignedOut),
            (500, r#"{"success":true}"#, RawRead::Failed),
            (200, "not json", RawRead::Failed),
            (200, "[1]", RawRead::Failed),
            (
                200,
                r#"{"success":false,"error":"x"}"#,
                RawRead::Body(Box::new(TasksResponse {
                    success: false,
                    error: Some("x".to_owned()),
                    ..TasksResponse::default()
                })),
            ),
        ];
        for (status, body, expected) in cases {
            let http = ScriptedHttp::new();
            http.expect_get(TASKS_URL, status, body);
            assert_eq!(
                block_on(read_tasks(&http, &abort)),
                expected,
                "{status} {body}"
            );
        }
    }

    #[test]
    fn a_failed_request_and_an_aborted_one_are_both_a_failed_read() {
        let abort = AbortHandle::new();
        let http = ScriptedHttp::new();
        http.expect(
            Method::Get,
            TASKS_URL,
            Err(HttpError::Timeout {
                url: TASKS_URL.to_owned(),
                after_ms: 6000,
            }),
        );
        assert_eq!(block_on(read_tasks(&http, &abort)), RawRead::Failed);

        let http = ScriptedHttp::new();
        http.expect_get(TASKS_URL, 200, r#"{"success":true}"#);
        abort.abort();
        assert_eq!(block_on(read_tasks(&http, &abort)), RawRead::Failed);
    }

    #[test]
    fn the_details_read_gives_the_json_whatever_the_status() {
        let http = ScriptedHttp::new();
        http.expect_get(
            "/api/tasks/a%20b",
            404,
            r#"{"success":false,"error":"Task not found"}"#,
        );
        let response = block_on(read_details(&http, "a b"));
        assert_eq!(
            response.map(|r| (r.success, r.error)),
            Some((false, Some("Task not found".to_owned())))
        );
        assert_eq!(http.requests()[0].timeout_ms, Some(10_000));
        assert!(!http.requests()[0].no_store);

        let http = ScriptedHttp::new();
        http.expect_get("/api/tasks/x", 200, "<html>");
        assert_eq!(block_on(read_details(&http, "x")), None);
    }

    #[test]
    fn the_typing_extension_posts_sixty_seconds_with_the_reason_typing() {
        let http = ScriptedHttp::new();
        http.expect_post(
            "/api/tasks/t1/extend",
            200,
            r#"{"success":true,"new_remaining_time":70,"new_auto_resubmit_timeout":130}"#,
        );
        let (ok, body) = block_on(post_typing_extend(&http, "t1"));
        assert!(ok);
        let body = body.expect("a body");
        assert!(body.success);
        assert_eq!(body.new_remaining_time, Some(70));
        let request = &http.requests()[0];
        assert!(
            matches!(&request.body, Body::Json(text) if text == r#"{"seconds":60,"reason":"typing"}"#),
            "{:?}",
            request.body
        );
        assert_eq!(request.timeout_ms, None);
    }

    #[test]
    fn a_refused_extension_keeps_its_code_and_a_broken_one_has_no_body() {
        let http = ScriptedHttp::new();
        http.expect_post(
            "/api/tasks/t1/extend",
            422,
            r#"{"success":false,"code":"extends_limit_reached"}"#,
        );
        let (ok, body) = block_on(post_typing_extend(&http, "t1"));
        assert!(!ok);
        assert!(body.is_some_and(|b| b.is_limit_reached()));

        let http = ScriptedHttp::new();
        http.expect_post("/api/tasks/t1/extend", 200, "oops");
        assert_eq!(block_on(post_typing_extend(&http, "t1")), (true, None));

        let http = ScriptedHttp::new();
        assert_eq!(block_on(post_typing_extend(&http, "t1")), (false, None));
    }

    #[test]
    fn the_prompts_read_keeps_the_page_as_it_is_unless_the_answer_is_a_good_one() {
        let http = RoutedHttp::new();
        http.answer(
            PROMPTS_URL,
            200,
            r#"{"status":"success","config":{"frontend_countdown":90}}"#,
        );
        let answer = block_on(read_prompts(&http)).expect("an answer");
        assert_eq!(answer.status, "success");
        assert_eq!(answer.config.map(|c| c.frontend_countdown), Some(90));
        let request = &http.requests()[0];
        assert!(request.no_store);
        assert_eq!(request.timeout_ms, Some(10_000));

        let http = RoutedHttp::new();
        http.answer(PROMPTS_URL, 503, r#"{"status":"success","config":{}}"#);
        assert_eq!(block_on(read_prompts(&http)), None);
        let http = RoutedHttp::new();
        http.answer(PROMPTS_URL, 200, "nope");
        assert_eq!(block_on(read_prompts(&http)), None);
        let http = RoutedHttp::new();
        http.fail(
            PROMPTS_URL,
            HttpError::Network {
                url: PROMPTS_URL.to_owned(),
                reason: "down".to_owned(),
            },
        );
        assert_eq!(block_on(read_prompts(&http)), None);
    }

    #[test]
    fn the_config_read_does_not_look_at_the_status() {
        let http = RoutedHttp::new();
        http.answer(CONFIG_URL, 500, r#"{"has_content":true,"prompt":"p"}"#);
        let config = block_on(read_config(&http)).expect("a config");
        assert!(config.has_content);
        assert_eq!(config.prompt, "p");
        assert_eq!(http.requests()[0].timeout_ms, Some(10_000));

        let http = RoutedHttp::new();
        http.answer(CONFIG_URL, 200, "<html>");
        assert!(block_on(read_config(&http)).is_err());
    }
}
