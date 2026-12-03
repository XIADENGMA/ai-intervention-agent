//! The tests of `tests/test_local_images_routes_r726.py` that the scenarios `images_routes_*`
//! cannot play: the order of the directives of a header, a limit that Python lowers for the test,
//! a queue that writes its snapshot, and what a task shows when it is dumped or printed.
//!
//! The scenarios hold the answers of the routes to Python, request by request. These tests hold
//! the rest of the file.

use std::net::SocketAddr;
use std::sync::Arc;

use ai_intervention_agent::clock::{Clock, ManualClock, SystemClock};
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::images::MAX_IMAGE_BYTES;
use ai_intervention_agent::notify::manager::NotificationManager;
use ai_intervention_agent::notify::settings::SettingsHandle;
use ai_intervention_agent::tasks::{NewTask, Task, TaskQueue};
use ai_intervention_agent::web::hosts::FixedCards;
use ai_intervention_agent::web::state::WebSettings;
use ai_intervention_agent::web::{self, AppState};
use aiia_types::PromptImage;
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, Request, StatusCode};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::json;
use tower::ServiceExt;

const PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0x63, 0xf8, 0xcf, 0xc0, 0xf0,
    0x1f, 0x00, 0x05, 0x00, 0x02, 0x01, 0xa1, 0xb0, 0xd1, 0xd4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];
const PORT: u16 = 8081;

fn b64(data: &[u8]) -> String {
    STANDARD.encode(data)
}

/// The router over a queue that the test holds.
fn app_over(queue: &Arc<TaskQueue>) -> Router {
    let clock: Arc<ManualClock> = Arc::new(ManualClock::new(1_000.0));
    let state = AppState::with_parts(
        "127.0.0.1".to_owned(),
        PORT,
        Arc::new(ConfigHandle::new(Config::default())),
        WebSettings::default(),
        clock.clone() as Arc<dyn Clock>,
        Arc::new(FixedCards::default()),
        Arc::clone(queue),
        Arc::new(NotificationManager::new(
            SettingsHandle::default(),
            clock,
            None,
        )),
    );
    web::app(state)
}

async fn send(
    app: &Router,
    method: &str,
    path: &str,
    body: Option<Vec<u8>>,
) -> (StatusCode, Vec<u8>) {
    let (status, _, bytes) = send_with_headers(app, method, path, body).await;
    (status, bytes)
}

async fn send_with_headers(
    app: &Router,
    method: &str,
    path: &str,
    body: Option<Vec<u8>>,
) -> (StatusCode, HeaderMap, Vec<u8>) {
    let mut builder = Request::builder()
        .method(method)
        .uri(path)
        .header("host", format!("127.0.0.1:{PORT}"));
    let payload = match body {
        Some(bytes) => {
            builder = builder
                .header("content-type", "application/json")
                .header("content-length", bytes.len().to_string());
            bytes
        }
        None => Vec::new(),
    };
    let mut request = builder.body(Body::from(payload)).expect("request");
    request
        .extensions_mut()
        .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 50_000))));
    let response = app.clone().oneshot(request).await.expect("served");
    let (parts, body) = response.into_parts();
    let bytes = to_bytes(body, 1 << 24).await.expect("body");
    (parts.status, parts.headers, bytes.to_vec())
}

fn clock() -> Arc<dyn Clock> {
    Arc::new(SystemClock::new())
}

/// `test_the_response_is_cacheable_inline_and_not_sniffable`. The scenario `images_routes_serve`
/// holds the headers of each answer, but the harness reads `cache-control` as a set whose order
/// does not matter. Python writes the directives in one order and the test compares the text, so
/// the order is held here.
#[tokio::test]
async fn the_response_is_cacheable_inline_and_not_sniffable() {
    let queue = Arc::new(TaskQueue::new(10, None, clock()));
    let app = app_over(&queue);
    let body = json!({
        "task_id": "t-headers",
        "prompt": "see the picture",
        "prompt_images": [{"data": b64(PNG)}],
    });
    let (status, _) = send(
        &app,
        "POST",
        "/api/tasks",
        Some(serde_json::to_vec(&body).expect("json")),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, headers, bytes) =
        send_with_headers(&app, "GET", "/api/tasks/t-headers/images/0", None).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, PNG);
    let header = |name: &str| headers.get(name).and_then(|value| value.to_str().ok());
    assert_eq!(header("cache-control"), Some("private, max-age=3600"));
    assert_eq!(header("content-disposition"), Some("inline"));
    assert_eq!(header("x-content-type-options"), Some("nosniff"));
    assert_eq!(header("content-type"), Some("image/png"));
}

/// `test_an_oversize_image_is_refused_but_the_task_survives`. Python lowers the limit of one
/// image to the size of the picture and posts a picture that is one byte longer. Here the
/// limit is the real one: the first entry is one byte over eight megabytes, and the second is a
/// small picture. The entry that is over the limit has no picture and the next one keeps its
/// place. The check was made against Python with the same body.
#[tokio::test]
async fn an_oversize_image_is_refused_but_the_task_survives() {
    let queue = Arc::new(TaskQueue::new(10, None, clock()));
    let app = app_over(&queue);
    let mut big = PNG.to_vec();
    big.resize(usize::try_from(MAX_IMAGE_BYTES).expect("limit") + 1, 0);
    let body = json!({
        "task_id": "t-big",
        "prompt": "see the picture",
        "prompt_images": [{"data": b64(&big)}, {"data": b64(PNG)}],
    });

    let (status, _) = send(
        &app,
        "POST",
        "/api/tasks",
        Some(serde_json::to_vec(&body).expect("json")),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (first, _) = send(&app, "GET", "/api/tasks/t-big/images/0", None).await;
    let (second, bytes) = send(&app, "GET", "/api/tasks/t-big/images/1", None).await;
    assert_eq!(first, StatusCode::NOT_FOUND);
    assert_eq!(second, StatusCode::OK);
    assert_eq!(bytes, PNG);
    assert!(queue.get_task("t-big").is_some());
}

/// `test_the_bytes_are_never_written_to_the_persisted_snapshot`.
#[test]
fn the_bytes_are_never_written_to_the_persisted_snapshot() {
    let dir = tempfile::tempdir().expect("temp dir");
    let snapshot = dir.path().join("tasks.json");
    let persisted = TaskQueue::new(5, Some(snapshot.clone()), clock());
    let mut new = NewTask::new("t-persist", "prompt ![x](/api/tasks/t-persist/images/0)");
    new.prompt_images = vec![Some(PromptImage {
        mime_type: "image/png".to_owned(),
        data: PNG.to_vec(),
    })];
    persisted.add_task(new).expect("added");

    let text = std::fs::read_to_string(&snapshot).expect("the snapshot");
    assert!(text.contains("t-persist"));
    assert!(!text.contains(&b64(PNG)), "the bytes are in the snapshot");
    assert!(!text.contains("prompt_images"));
    drop(persisted);

    let restored = TaskQueue::new(5, Some(snapshot), clock());
    let task = restored
        .get_task("t-persist")
        .expect("the task is restored");
    assert!(task.prompt_images.is_empty());
}

/// `test_the_model_keeps_the_bytes_out_of_dumps_and_reprs`, the dumps. The model of Python is a
/// pydantic class, and `model_dump` and `model_dump_json` leave the images out. The `Task` of
/// Rust has no `Serialize`, so it has no dump to leave them out of. The routes that show a task
/// build their JSON field by field, and `images_routes_hidden` holds those. What is left to hold
/// is that no one derives `Serialize` for a task or an image: the call below does not compile
/// for a type that has it.
#[test]
fn a_task_and_its_images_cannot_be_serialized() {
    trait AmbiguousIfSerialize<A> {
        fn check() {}
    }
    impl<T: ?Sized> AmbiguousIfSerialize<()> for T {}
    impl<T: ?Sized + serde::Serialize> AmbiguousIfSerialize<u8> for T {}

    <Task as AmbiguousIfSerialize<_>>::check();
    <PromptImage as AmbiguousIfSerialize<_>>::check();
}

/// `test_the_model_keeps_the_bytes_out_of_dumps_and_reprs`, the repr. Python leaves the field
/// out of it. Rust prints the field with the size of each image and not its bytes, which keeps a
/// log line short all the same. The place of an entry that failed validation is kept.
#[test]
fn a_task_prints_the_size_of_its_images_and_not_their_bytes() {
    let queue = TaskQueue::new(5, None, clock());
    let mut new = NewTask::new("t-model", "p");
    new.prompt_images = vec![
        Some(PromptImage {
            mime_type: "image/png".to_owned(),
            data: PNG.repeat(50),
        }),
        None,
    ];
    queue.add_task(new).expect("added");
    let task = queue.get_task("t-model").expect("the task");

    let printed = format!("{task:?}");

    assert!(printed.contains("bytes: 3500"), "{printed}");
    assert!(
        !printed.contains("137, 80, 78, 71"),
        "the bytes are printed"
    );
    assert!(printed.len() < 1_000, "{} characters", printed.len());
    assert_eq!(task.prompt_images.len(), 2);
}

/// `test_add_task_defaults_to_no_images`.
#[test]
fn add_task_defaults_to_no_images() {
    let queue = TaskQueue::new(5, None, clock());
    queue
        .add_task(NewTask::new("t-default", "plain prompt"))
        .expect("added");

    let task = queue.get_task("t-default").expect("the task");
    assert!(task.prompt_images.is_empty());
}
