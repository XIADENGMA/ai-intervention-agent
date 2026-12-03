//! The headers of every answer of the web interface.
//!
//! Two rules hold for all routes. No answer sets a header that belongs to one hop of the
//! connection (PEP 3333 forbids it to a WSGI application, and Waitress raises). A `Content-Type`
//! names each of its parameters once. The Python tests of r861 and r864 sweep the routes of the
//! old server for both. This test sweeps the routes that `contract/routes.json` lists, on the
//! router, before hyper adds the framing of the connection.
//!
//! Locks `tests/test_no_hop_by_hop_response_headers_r864.py` (`TestTheStream`, `TestEveryResponse`)
//! and `tests/test_content_type_names_each_parameter_once_r861.py` (`TestTheTwoRoutes`,
//! `TestEveryRoute`). The `TestTheSource` classes of both files read the Python modules and the
//! tests of their own checkers, and have no counterpart. The Python test that serves the stream
//! through Waitress has none either: PEP 3333 is a rule of WSGI, and the stream here is a body of
//! hyper that a test reads from the router.

use std::collections::{BTreeMap, BTreeSet};
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;

use ai_intervention_agent::assets::embedded::Root;
use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::notify::manager::NotificationManager;
use ai_intervention_agent::notify::settings::SettingsHandle;
use ai_intervention_agent::tasks::{DEFAULT_MAX_TASKS, NewTask, TaskQueue};
use ai_intervention_agent::web::hosts::FixedCards;
use ai_intervention_agent::web::state::WebSettings;
use ai_intervention_agent::web::{self, AppState};
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, Request};
use futures_util::StreamExt;
use serde_json::{Value, json};
use tower::ServiceExt;

const STREAM: &str = "/api/events";
const TASK_ID: &str = "r861-task";
const PORT: u16 = 8081;
/// Paths that no rule matches: the answer is a `404`, in JSON under `/api/` and a page elsewhere.
const UNMATCHED: [&str; 3] = ["/api/nothing", "/metrics", "/nothing-here"];
/// What `wsgiref.util.is_hop_by_hop` knows.
const HOP_BY_HOP: [&str; 8] = [
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailers",
    "transfer-encoding",
    "upgrade",
];
/// Routes of the old server that belong to the slice of the web process. Until it is merged the
/// router answers them with a `404`, and the sweep still reads the head of that answer.
const NOT_YET_SERVED: [&str; 2] = ["/api/lease", "/api/lease/release"];
/// The methods that a client may try on a route that does not serve it.
const TRIED_METHODS: [&str; 5] = ["GET", "POST", "PUT", "PATCH", "DELETE"];
const FILE_ROUTES: [&str; 7] = [
    "/static/css/",
    "/static/js/",
    "/static/locales/",
    "/static/lottie/",
    "/icons/",
    "/sounds/",
    "/fonts/",
];

struct Rule {
    path: String,
    methods: Vec<String>,
}

/// The routes of the old server, as `contract/routes.json` lists them.
fn rules() -> Vec<Rule> {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contract/routes.json");
    let text = std::fs::read_to_string(&file).expect("contract/routes.json");
    let data: Value = serde_json::from_str(&text).expect("routes.json is JSON");
    data["routes"]
        .as_array()
        .expect("routes")
        .iter()
        .map(|rule| Rule {
            path: rule["path"].as_str().expect("path").to_owned(),
            methods: rule["methods"]
                .as_array()
                .expect("methods")
                .iter()
                .map(|method| method.as_str().expect("method").to_owned())
                .collect(),
        })
        .collect()
}

/// A URL that the rule matches: `0` for an integer part and `text` for any other.
fn fill(rule: &str, text: &str) -> String {
    let mut out = String::new();
    let mut rest = rule;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let end = start + rest[start..].find('>').expect("a closed placeholder");
        let spec = &rest[start + 1..end];
        out.push_str(if spec.starts_with("int:") { "0" } else { text });
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Whether the route `rule` serves `url`. A part in angle brackets takes any one segment, and an
/// integer part only digits.
fn serves(rule: &str, url: &str) -> bool {
    let wanted: Vec<&str> = rule.split('/').collect();
    let given: Vec<&str> = url.split('/').collect();
    wanted.len() == given.len()
        && wanted
            .iter()
            .zip(&given)
            .all(|(want, got)| match want.strip_prefix('<') {
                Some(spec) if spec.starts_with("int:") => {
                    !got.is_empty() && got.bytes().all(|byte| byte.is_ascii_digit())
                }
                Some(_) => !got.is_empty(),
                None => want == got,
            })
}

/// One file per extension of the directory behind a file route, the first by name and none of the
/// precompressed copies. A route can have no directory at all.
fn real_files(prefix: &str) -> Vec<String> {
    let (root, directory) = match prefix {
        "/static/css/" => (Root::Static, "css/"),
        "/static/js/" => (Root::Static, "js/"),
        "/static/locales/" => (Root::Static, "locales/"),
        "/static/lottie/" => (Root::Static, "lottie/"),
        "/icons/" => (Root::Icons, ""),
        "/sounds/" => (Root::Sounds, ""),
        "/fonts/" => return Vec::new(),
        other => panic!("{other} is no file route"),
    };
    let mut chosen: BTreeMap<String, String> = BTreeMap::new();
    for path in root.paths() {
        let Some(name) = path.strip_prefix(directory) else {
            continue;
        };
        if name.contains('/') || name.ends_with(".br") || name.ends_with(".gz") {
            continue;
        }
        let extension = name.rsplit_once('.').map_or("", |(_, extension)| extension);
        chosen
            .entry(extension.to_owned())
            .or_insert_with(|| name.to_owned());
    }
    let mut names: Vec<String> = chosen.into_values().collect();
    names.sort();
    names
}

/// The prefix of a file route, `None` for any other rule.
fn file_route_prefix(rule: &str) -> Option<&str> {
    rule.strip_suffix("<filename>")
}

struct Reply {
    status: u16,
    headers: HeaderMap,
}

impl Reply {
    fn header(&self, name: &str) -> &str {
        self.headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
    }

    fn hop_by_hop(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .headers
            .keys()
            .map(|name| name.as_str().to_ascii_lowercase())
            .filter(|name| HOP_BY_HOP.contains(&name.as_str()))
            .collect();
        names.sort();
        names.dedup();
        names
    }
}

struct Rig {
    app: Router,
    state: AppState,
    clock: Arc<ManualClock>,
}

impl Rig {
    /// A Web UI on this computer with one waiting task.
    fn new() -> Self {
        let clock = Arc::new(ManualClock::new(1_700_000_000.0));
        let tasks = Arc::new(TaskQueue::new(DEFAULT_MAX_TASKS, None, clock.clone()));
        let mut task = NewTask::new(TASK_ID, "r861");
        task.auto_resubmit_timeout = 0;
        tasks.add_task(task).expect("a task");
        let state = AppState::with_parts(
            "127.0.0.1".to_owned(),
            PORT,
            Arc::new(ConfigHandle::new(Config::default())),
            WebSettings::default(),
            clock.clone(),
            Arc::new(FixedCards::default()),
            tasks,
            Arc::new(NotificationManager::new(
                SettingsHandle::default(),
                clock.clone(),
                None,
            )),
        );
        Self {
            app: web::app(state.clone()),
            state,
            clock,
        }
    }

    /// Ask for `url`. The body is read to its end, which a stream never reaches: use `open` there.
    async fn ask(&self, method: &str, url: &str, encoding: &str) -> (Reply, Vec<u8>) {
        let response = self.send(method, url, encoding).await;
        let (parts, body) = response.into_parts();
        let bytes = to_bytes(body, 64 << 20).await.expect("the body");
        let reply = Reply {
            status: parts.status.as_u16(),
            headers: parts.headers,
        };
        (reply, bytes.to_vec())
    }

    async fn send(&self, method: &str, url: &str, encoding: &str) -> axum::response::Response {
        // A second per request keeps the limit of ten requests a second out of the way.
        self.clock.advance(1.0);
        let mut builder = Request::builder()
            .method(method)
            .uri(url)
            .header("host", format!("127.0.0.1:{PORT}"));
        if !encoding.is_empty() {
            builder = builder.header("accept-encoding", encoding);
        }
        let mut request = builder.body(Body::empty()).expect("request");
        request.extensions_mut().insert(ConnectInfo(SocketAddr::new(
            "127.0.0.1".parse().expect("address"),
            50_000,
        )));
        self.app.clone().oneshot(request).await.expect("served")
    }

    /// The head of an answer whose body is not read.
    async fn head_of(&self, method: &str, url: &str) -> Reply {
        let response = self.send(method, url, "").await;
        Reply {
            status: response.status().as_u16(),
            headers: response.headers().clone(),
        }
    }

    /// The head of the answer to a request that asks for the stream, which is not read to its end.
    async fn answer_head(&self, method: &str, url: &str) -> Reply {
        if url == STREAM && method == "GET" {
            return self.head_of(method, url).await;
        }
        self.ask(method, url, "").await.0
    }
}

/// Every URL to ask with `GET`, by the rule it exercises, the stream included. A file route is
/// asked for a file that exists and for one that does not.
fn get_urls(rules: &[Rule]) -> BTreeMap<String, Vec<String>> {
    let mut urls = BTreeMap::new();
    for rule in rules
        .iter()
        .filter(|rule| rule.methods.iter().any(|m| m == "GET"))
    {
        let mut found = Vec::new();
        if rule.path == "/static/<path:filename>" {
            found.push("/static/css/main.css".to_owned());
            found.push("/static/nothing/at/all.css".to_owned());
        } else if let Some(prefix) = file_route_prefix(&rule.path) {
            found.push(format!(
                "{prefix}{}",
                real_files(prefix)
                    .first()
                    .map_or("missing.bin", String::as_str)
            ));
            found.push(format!("{prefix}missing.bin"));
        } else {
            found.push(fill(&rule.path, "x"));
        }
        urls.insert(rule.path.clone(), found);
    }
    urls
}

/// `(method, url)` for every method that an `/api/` URL is refused with by the route table
/// itself. A method that another rule of the same path serves is not asked, because that would
/// run a handler.
fn wrong_method_requests(rules: &[Rule]) -> BTreeSet<(String, String)> {
    let mut found = BTreeSet::new();
    for rule in rules.iter().filter(|rule| rule.path.starts_with("/api/")) {
        let url = fill(&rule.path, "x");
        let allowed: BTreeSet<&str> = rules
            .iter()
            .filter(|other| serves(&other.path, &url))
            .flat_map(|other| other.methods.iter().map(String::as_str))
            .collect();
        for method in TRIED_METHODS {
            if !allowed.contains(method) {
                found.insert((method.to_owned(), url.clone()));
            }
        }
    }
    found
}

/// `OPTIONS` is answered for every route, whether a handler exists or not.
fn option_urls(rules: &[Rule]) -> BTreeSet<String> {
    rules
        .iter()
        .map(|rule| {
            if rule.path == "/static/<path:filename>" {
                "/static/css/main.css".to_owned()
            } else if let Some(prefix) = file_route_prefix(&rule.path) {
                format!(
                    "{prefix}{}",
                    real_files(prefix)
                        .first()
                        .map_or("missing.bin", String::as_str)
                )
            } else {
                fill(&rule.path, "x")
            }
        })
        .collect()
}

/// Locks `TestEveryResponse` of r864: `test_the_sweep_reaches_every_route_and_is_not_small`,
/// `test_no_get_answer_names_a_hop_by_hop_header`, `test_no_refusal_of_a_method_names_one`,
/// `test_no_answer_to_options_names_one`. The router answers a method that a route does not
/// serve with 405, and the two `/api/lease` routes are not served yet (another slice), so they
/// answer 404 and the sweep lets that pass.
#[tokio::test]
async fn no_answer_names_a_hop_by_hop_header() {
    let rig = Rig::new();
    let rules = rules();
    let urls = get_urls(&rules);
    let get_rules: BTreeSet<&str> = rules
        .iter()
        .filter(|rule| rule.methods.iter().any(|method| method == "GET"))
        .map(|rule| rule.path.as_str())
        .collect();
    assert_eq!(
        urls.keys().map(String::as_str).collect::<BTreeSet<_>>(),
        get_rules
    );
    assert!(urls[STREAM].iter().any(|url| url == STREAM));
    let asked: Vec<&str> = urls
        .values()
        .flatten()
        .map(String::as_str)
        .chain(UNMATCHED)
        .collect();
    assert!(asked.len() >= 40, "the sweep is small: {}", asked.len());
    for url in UNMATCHED {
        assert_eq!(rig.answer_head("GET", url).await.status, 404, "{url}");
    }
    let refused = wrong_method_requests(&rules);
    assert!(refused.len() >= 100, "{}", refused.len());
    assert!(refused.contains(&("GET".to_owned(), "/api/submit".to_owned())));
    assert!(option_urls(&rules).len() >= 50);

    let mut offenders: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for url in &asked {
        let names = rig.answer_head("GET", url).await.hop_by_hop();
        if !names.is_empty() {
            offenders.insert(format!("GET {url}"), names);
        }
    }
    let mut not_served = BTreeSet::new();
    for (method, url) in &refused {
        let reply = rig.answer_head(method, url).await;
        if reply.status == 404 {
            not_served.insert(url.as_str());
        } else {
            assert_eq!(reply.status, 405, "{method} {url}");
        }
        let names = reply.hop_by_hop();
        if !names.is_empty() {
            offenders.insert(format!("{method} {url}"), names);
        }
    }
    assert!(
        not_served.iter().all(|url| NOT_YET_SERVED.contains(url)),
        "routes that the old server has and the router lacks: {not_served:?}"
    );
    assert_eq!(
        rig.answer_head("GET", "/api/submit").await.status,
        405,
        "a route that exists refuses the method"
    );
    for url in option_urls(&rules) {
        let names = rig.answer_head("OPTIONS", &url).await.hop_by_hop();
        if !names.is_empty() {
            offenders.insert(format!("OPTIONS {url}"), names);
        }
    }
    assert_eq!(offenders, BTreeMap::new());
}

/// Locks `TestTheStream` of r864: `test_the_answer_names_no_hop_by_hop_header`,
/// `test_what_happens_on_the_bus_reaches_the_client_of_that_server` and
/// `test_the_stream_leaves_no_subscriber_behind`, and
/// `TestEveryResponse::test_the_stream_is_the_one_answer_the_others_could_not_stand_in_for`.
#[tokio::test]
async fn the_stream_answers_with_end_to_end_headers_and_leaves_no_subscriber() {
    let rig = Rig::new();
    let before = rig.state.events.subscriber_count();

    let response = rig.send("GET", STREAM, "").await;
    assert_eq!(response.status(), 200);
    let head = Reply {
        status: 200,
        headers: response.headers().clone(),
    };
    assert_eq!(
        head.header("content-type"),
        "text/event-stream; charset=utf-8"
    );
    assert_eq!(head.header("cache-control"), "no-cache");
    assert_eq!(head.header("x-accel-buffering"), "no");
    assert_eq!(head.hop_by_hop(), Vec::<String>::new());

    let mut stream = response.into_body().into_data_stream();
    let first = stream.next().await.expect("a frame").expect("a chunk");
    assert_eq!(&first[..], b": connected\n\n");
    assert_eq!(rig.state.events.subscriber_count(), before + 1);

    rig.state
        .events
        .emit("task_changed", &json!({"task_id": "r864"}));
    let mut seen = String::new();
    while !seen.contains("data: {\"task_id\": \"r864\"}\n\n") {
        let chunk = tokio::time::timeout(std::time::Duration::from_secs(5), stream.next())
            .await
            .expect("the event arrives")
            .expect("a frame")
            .expect("a chunk");
        seen.push_str(&String::from_utf8_lossy(&chunk));
    }
    assert!(seen.contains("event: task_changed\n"), "{seen}");

    drop(stream);
    for _ in 0..100 {
        if rig.state.events.subscriber_count() == before {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!(rig.state.events.subscriber_count(), before);
}

fn parameter_names(content_type: &str) -> Vec<String> {
    content_type
        .split(';')
        .skip(1)
        .filter(|part| !part.trim().is_empty())
        .map(|part| {
            part.split_once('=')
                .map_or(part, |(name, _)| name)
                .trim()
                .to_ascii_lowercase()
        })
        .collect()
}

fn repeated_parameters(content_type: &str) -> Vec<String> {
    let names = parameter_names(content_type);
    let repeated: BTreeSet<&String> = names
        .iter()
        .filter(|name| names.iter().filter(|other| other == name).count() > 1)
        .collect();
    repeated.into_iter().cloned().collect()
}

/// The URLs of the second sweep. It leaves the stream out and asks the task and the export by
/// the names that the test gives them.
fn content_type_urls(rules: &[Rule]) -> BTreeMap<String, Vec<String>> {
    let mut urls = BTreeMap::new();
    for rule in rules
        .iter()
        .filter(|rule| rule.methods.iter().any(|method| method == "GET"))
        .filter(|rule| rule.path != STREAM)
    {
        let found = if rule.path == "/static/<path:filename>" {
            vec![
                "/static/css/main.css".to_owned(),
                "/static/nothing/at/all.css".to_owned(),
            ]
        } else if let Some(prefix) = file_route_prefix(&rule.path) {
            let mut found: Vec<String> = real_files(prefix)
                .into_iter()
                .map(|name| format!("{prefix}{name}"))
                .collect();
            found.push(format!("{prefix}missing.bin"));
            found
        } else {
            vec![fill(&rule.path, TASK_ID)]
        };
        urls.insert(rule.path.clone(), found);
    }
    urls.insert(
        "/api/tasks/export".to_owned(),
        vec![
            "/api/tasks/export".to_owned(),
            "/api/tasks/export?format=markdown".to_owned(),
            "/api/tasks/export?format=nonsense".to_owned(),
        ],
    );
    urls
}

/// Locks `TestEveryRoute` of r861: `test_the_sweep_asks_every_get_route_and_is_not_empty`,
/// `test_no_route_names_a_parameter_of_its_content_type_twice` and
/// `test_repeated_parameters_names_what_it_finds`, which the two helpers of this file stand for.
#[tokio::test]
async fn no_route_names_a_parameter_of_its_content_type_twice() {
    let rig = Rig::new();
    let rules = rules();
    let urls = content_type_urls(&rules);
    let get_rules: BTreeSet<&str> = rules
        .iter()
        .filter(|rule| rule.methods.iter().any(|method| method == "GET"))
        .filter(|rule| rule.path != STREAM)
        .map(|rule| rule.path.as_str())
        .collect();
    assert_eq!(
        urls.keys().map(String::as_str).collect::<BTreeSet<_>>(),
        get_rules
    );
    assert!(urls.values().all(|group| !group.is_empty()));
    let asked = urls.values().map(Vec::len).sum::<usize>();
    assert!(asked >= 40, "the sweep is small: {asked}");

    let mut offenders = Vec::new();
    let mut statuses: BTreeMap<&str, BTreeSet<u16>> = BTreeMap::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    // Compression is part of the sweep, because it rewrites the head of a file answer.
    for (rule, group) in &urls {
        for url in group {
            for encoding in ["", "gzip"] {
                let (reply, _) = rig.ask("GET", url, encoding).await;
                let content_type = reply.header("content-type").to_owned();
                statuses
                    .entry(rule.as_str())
                    .or_default()
                    .insert(reply.status);
                if !repeated_parameters(&content_type).is_empty() {
                    let shown = if encoding.is_empty() { "-" } else { encoding };
                    offenders.push(format!("{url} [{shown}] {} {content_type}", reply.status));
                }
                seen.insert(content_type);
            }
        }
    }
    assert_eq!(offenders, Vec::<String>::new());
    // A sweep that read no header finds no offender, so it must have seen what the routes send.
    for want in [
        "application/json",
        "text/markdown; charset=utf-8",
        "text/plain; version=0.0.4; charset=utf-8",
    ] {
        assert!(
            seen.contains(want),
            "no answer had the type {want}: {seen:?}"
        );
    }
    for prefix in FILE_ROUTES {
        let answered = &statuses[format!("{prefix}<filename>").as_str()];
        assert!(answered.contains(&404), "{prefix}");
        assert_eq!(
            answered.contains(&200),
            !real_files(prefix).is_empty(),
            "{prefix}"
        );
    }
    assert_eq!(statuses["/api/tasks/export"], BTreeSet::from([200, 400]));
}

/// Locks `TestTheTwoRoutes::test_metrics_answers_with_the_header_prometheus_clients_send` and
/// `test_metrics_body_is_still_the_exposition_text` of r861.
#[tokio::test]
async fn metrics_answer_with_the_header_that_prometheus_clients_send() {
    let rig = Rig::new();
    let (reply, body) = rig.ask("GET", "/api/system/metrics", "").await;
    assert_eq!(reply.status, 200);
    let content_type = reply.header("content-type");
    assert_eq!(content_type, "text/plain; version=0.0.4; charset=utf-8");
    let mut parts = content_type.split(';').map(str::trim);
    assert_eq!(parts.next(), Some("text/plain"));
    assert_eq!(
        parts.collect::<Vec<_>>(),
        ["version=0.0.4", "charset=utf-8"]
    );

    let text = String::from_utf8(body).expect("UTF-8");
    assert!(text.starts_with("# HELP "), "{text}");
    assert!(text.contains("aiia_uptime_seconds"));
    assert!(text.ends_with('\n'));
}

/// Locks `TestTheTwoRoutes::test_markdown_export_names_the_charset_once` (three requests) and
/// `test_markdown_export_is_otherwise_unchanged` of r861.
#[tokio::test]
async fn a_markdown_export_names_the_charset_once() {
    let rig = Rig::new();
    for name in ["markdown", "MARKDOWN", "Markdown"] {
        let (reply, _) = rig
            .ask("GET", &format!("/api/tasks/export?format={name}"), "")
            .await;
        assert_eq!(reply.status, 200, "{name}");
        assert_eq!(
            reply.header("content-type"),
            "text/markdown; charset=utf-8",
            "{name}"
        );
    }

    let (reply, body) = rig
        .ask("GET", "/api/tasks/export?format=markdown", "")
        .await;
    // The contract harness only checks that the header is there, because the stamp is the clock.
    // This clock is manual: it started at 1,700,000,000 (2023-11-14 22:13:20 UTC) and moved one
    // second for each of the four requests, so the whole name is known.
    assert_eq!(
        reply.header("content-disposition"),
        "attachment; filename=\"ai-intervention-agent-tasks-20231114T221324Z.md\""
    );
    let text = String::from_utf8(body).expect("UTF-8");
    assert!(text.contains(&format!("`{TASK_ID}`")), "{text}");
    assert!(text.ends_with('\n'));
}

/// Locks `TestTheTwoRoutes::test_json_export_still_answers_json` of r861.
#[tokio::test]
async fn the_json_export_and_the_health_check_answer_plain_json() {
    let rig = Rig::new();
    let (export, _) = rig.ask("GET", "/api/tasks/export", "").await;
    assert_eq!(export.status, 200);
    assert_eq!(export.header("content-type"), "application/json");
    // One second after the start of the manual clock, 2023-11-14 22:13:21 UTC. The contract
    // harness checks only that the header is there.
    assert_eq!(
        export.header("content-disposition"),
        "attachment; filename=\"ai-intervention-agent-tasks-20231114T221321Z.json\""
    );

    let (health, _) = rig.ask("GET", "/api/system/health", "").await;
    assert_eq!(health.header("content-type"), "application/json");
    assert!(repeated_parameters(health.header("content-type")).is_empty());
}
