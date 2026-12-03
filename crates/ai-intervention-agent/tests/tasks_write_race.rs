//! Many answers to one task at the same moment: exactly one is taken.
//!
//! `TaskQueue::complete_task` takes the first answer and refuses the rest. Two routes end in it,
//! `POST /api/tasks/<id>/submit` and `POST /api/submit`. A double click, two browser tabs and the
//! countdown that meets a manual submit all send answers at once. Each test sends them from many
//! threads and checks that one request got `200`, every other got `409`, and the task and the
//! page hold the answer of the winner and no other.

use std::net::SocketAddr;

use ai_intervention_agent::tasks::{NewTask, TaskEvent, TaskStatus};
use ai_intervention_agent::web::{self, AppState};
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::Request;
use serde_json::{Value, json};
use tokio::sync::broadcast::Receiver;
use tokio::task::JoinSet;
use tower::ServiceExt;

/// Each route allows 60 requests a minute, and the clock of a test state does not move.
const ANSWERS_PER_ROUTE: usize = 48;
const FORM: &str = "application/x-www-form-urlencoded";
const JSON_TYPE: &str = "application/json";

async fn post(app: Router, path: &str, content_type: &str, body: String) -> (u16, Value) {
    let mut request = Request::builder()
        .method("POST")
        .uri(path)
        .header("host", "127.0.0.1:8081")
        .header("content-type", content_type)
        .header("content-length", body.len().to_string())
        .body(Body::from(body))
        .expect("request");
    request
        .extensions_mut()
        .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 50_000))));
    let response = app.oneshot(request).await.expect("served");
    let status = response.status().as_u16();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.expect("body");
    (status, serde_json::from_slice(&bytes).expect("a JSON body"))
}

async fn by_task_route(app: Router, number: usize) -> (u16, Value) {
    let body = format!("feedback_text=task+route+{number}");
    post(app, "/api/tasks/race/submit", FORM, body).await
}

async fn by_page_route(app: Router, number: usize) -> (u16, Value) {
    let body = json!({"task_id": "race", "feedback_text": format!("page route {number}")});
    post(app, "/api/submit", JSON_TYPE, body.to_string()).await
}

fn state_with_one_task() -> AppState {
    let state = AppState::for_tests();
    state
        .tasks
        .add_task(NewTask::new("race", "which one?"))
        .expect("the queue takes the task");
    state
}

/// Checks the statuses of every request, and returns the answer that the task holds.
fn one_winner(answers: &[(u16, Value)], state: &AppState) -> String {
    let wins = answers.iter().filter(|(status, _)| *status == 200).count();
    assert_eq!(wins, 1, "exactly one request is answered with 200");
    for (status, body) in answers.iter().filter(|(status, _)| *status != 200) {
        assert_eq!(*status, 409, "the others are refused: {body}");
        assert_eq!(body["error"], "task_already_answered", "{body}");
    }
    let task = state.tasks.get_task("race").expect("the task stays");
    assert_eq!(task.status, TaskStatus::Completed);
    let result = task.result.as_ref().expect("the answer of the winner");
    result["user_input"]
        .as_str()
        .expect("the answer is text")
        .to_owned()
}

fn completions(events: &mut Receiver<TaskEvent>) -> usize {
    let mut count = 0;
    while let Ok(event) = events.try_recv() {
        if event.payload()["new_status"] == "completed" {
            count += 1;
        }
    }
    count
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn parallel_task_submits_take_one_answer() {
    let state = state_with_one_task();
    let mut events = state.tasks.subscribe();
    let app = web::app(state.clone());
    let mut racers = JoinSet::new();
    for number in 0..ANSWERS_PER_ROUTE {
        racers.spawn(by_task_route(app.clone(), number));
    }
    let answers = racers.join_all().await;
    let kept = one_winner(&answers, &state);
    assert!(kept.starts_with("task route "), "{kept}");
    assert_eq!(
        completions(&mut events),
        1,
        "the queue completed the task once"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn parallel_page_submits_take_one_answer() {
    let state = state_with_one_task();
    let mut events = state.tasks.subscribe();
    let app = web::app(state.clone());
    let mut racers = JoinSet::new();
    for number in 0..ANSWERS_PER_ROUTE {
        racers.spawn(by_page_route(app.clone(), number));
    }
    let answers = racers.join_all().await;
    let kept = one_winner(&answers, &state);
    assert!(kept.starts_with("page route "), "{kept}");
    let page = state.single_task.snapshot();
    let on_page = page
        .feedback_result
        .expect("the winner left its answer on the page");
    assert_eq!(
        on_page["user_input"],
        json!(kept),
        "a refused request left no answer"
    );
    assert_eq!(
        completions(&mut events),
        1,
        "the queue completed the task once"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn parallel_submits_on_both_routes_take_one_answer() {
    let state = state_with_one_task();
    let mut events = state.tasks.subscribe();
    let app = web::app(state.clone());
    let mut racers = JoinSet::new();
    for number in 0..ANSWERS_PER_ROUTE / 2 {
        racers.spawn(by_task_route(app.clone(), number));
        racers.spawn(by_page_route(app.clone(), number));
    }
    let answers = racers.join_all().await;
    let kept = one_winner(&answers, &state);
    let page = state.single_task.snapshot();
    match page.feedback_result {
        Some(on_page) => {
            assert!(kept.starts_with("page route "), "{kept}");
            assert_eq!(on_page["user_input"], json!(kept));
        }
        None => assert!(kept.starts_with("task route "), "{kept}"),
    }
    assert_eq!(
        completions(&mut events),
        1,
        "the queue completed the task once"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn parallel_submits_to_many_tasks_answer_each_once() {
    let state = AppState::for_tests();
    for number in 0..8 {
        state
            .tasks
            .add_task(NewTask::new(format!("task{number}"), "which one?"))
            .expect("the queue takes the task");
    }
    let app = web::app(state.clone());
    let mut racers = JoinSet::new();
    for number in 0..40 {
        let app = app.clone();
        racers.spawn(async move {
            let task = number % 8;
            let path = format!("/api/tasks/task{task}/submit");
            let (status, _) = post(app, &path, FORM, format!("feedback_text=from+{number}")).await;
            (task, status)
        });
    }
    let answers = racers.join_all().await;
    for task in 0..8 {
        let wins = answers
            .iter()
            .filter(|(id, status)| *id == task && *status == 200)
            .count();
        assert_eq!(wins, 1, "task{task} was answered once");
    }
}
