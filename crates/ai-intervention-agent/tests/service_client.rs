//! The checks of the service manager against real sockets: a port that listens, a Web UI that
//! answers as this service does and one that does not, and a port that nobody listens on.

mod service_support;

use std::time::Duration;

use ai_intervention_agent::mcp::web_client::WebClient;
use ai_intervention_agent::service::client::{
    Checks, WebUiNow, is_web_service_running, update_web_content,
};
use ai_intervention_agent::service::version::HealthNotes;
use serde_json::{Value, json};
use service_support::{Canned, MANAGER, Scripted, capture_lines, taken, target_at};
use tokio::net::TcpListener;

const SHORT: Duration = Duration::from_millis(500);

/// A port that was free a moment ago and nobody listens on.
async fn dead_port() -> u16 {
    let probe = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    probe.local_addr().expect("address").port()
}

fn messages(lines: &Value) -> Vec<&str> {
    lines
        .as_array()
        .expect("lines")
        .iter()
        .map(|line| line[1].as_str().expect("text"))
        .collect()
}

#[tokio::test]
async fn a_listening_port_is_running_and_a_closed_one_is_not() {
    let server = Scripted::start().await;
    let (lines, guard) = capture_lines(&[MANAGER]);
    assert!(is_web_service_running("127.0.0.1", i64::from(server.port), SHORT).await);
    let dead = dead_port().await;
    assert!(!is_web_service_running("127.0.0.1", i64::from(dead), SHORT).await);
    drop(guard);
    assert_eq!(
        taken(&lines),
        json!([
            [
                "debug",
                format!("Web 服务运行中: 127.0.0.1:{}", server.port)
            ],
            ["debug", format!("Web 服务未运行: 127.0.0.1:{dead}")],
        ])
    );
}

#[tokio::test]
async fn a_wildcard_host_is_reached_through_localhost() {
    let server = Scripted::start().await;
    let (lines, guard) = capture_lines(&[MANAGER]);
    assert!(is_web_service_running("0.0.0.0", i64::from(server.port), SHORT).await);
    drop(guard);
    assert_eq!(
        taken(&lines),
        json!([[
            "debug",
            format!("Web 服务运行中: localhost:{}", server.port)
        ]])
    );
}

#[tokio::test]
async fn a_port_out_of_range_is_refused_and_named() {
    let (lines, guard) = capture_lines(&[MANAGER]);
    for port in [0_i64, -1, 65_536, 70_000] {
        assert!(!is_web_service_running("127.0.0.1", port, SHORT).await);
    }
    drop(guard);
    assert_eq!(
        taken(&lines),
        json!([
            ["error", "无效端口号: 0"],
            ["error", "无效端口号: -1"],
            ["error", "无效端口号: 65536"],
            ["error", "无效端口号: 70000"],
        ])
    );
}

#[tokio::test]
async fn the_health_check_wants_the_answer_of_this_service() {
    let server = Scripted::start().await;
    let target = server.target();
    let http = WebClient::new().expect("client");
    let notes = HealthNotes::new();
    let checks = Checks {
        http: &http,
        notes: &notes,
        own_version: "1.9.2",
    };

    server.answer(200, r#"{"status":"ok","version":"1.9.2"}"#);
    let (lines, guard) = capture_lines(&[MANAGER]);
    assert!(checks.health_check_service(&target).await);
    drop(guard);
    assert_eq!(
        messages(&taken(&lines)),
        [
            format!("Web 服务运行中: 127.0.0.1:{}", server.port).as_str(),
            "服务健康检查通过"
        ]
    );
    assert_eq!(server.seen().last().expect("a request").path, "/api/health");

    // Another program on the port answers 200 and a page. It is not the Web UI, and the note
    // about it is written once.
    server.answer(200, "<html>It works</html>");
    let (lines, guard) = capture_lines(&[MANAGER]);
    assert!(!checks.health_check_service(&target).await);
    assert!(!checks.health_check_service(&target).await);
    drop(guard);
    let lines = taken(&lines);
    let warnings: Vec<&Value> = lines
        .as_array()
        .expect("lines")
        .iter()
        .filter(|line| line[0] == "warning")
        .collect();
    assert_eq!(warnings.len(), 1, "{lines}");
    assert!(
        warnings[0][1]
            .as_str()
            .expect("text")
            .contains("'<html>It works</html>'")
    );

    server.answer(500, "boom");
    let (lines, guard) = capture_lines(&[MANAGER]);
    assert!(!checks.health_check_service(&target).await);
    drop(guard);
    assert!(
        messages(&taken(&lines)).contains(&"服务健康检查失败，状态码: 500"),
        "a refused check names the status"
    );
}

#[tokio::test]
async fn a_dead_port_gets_no_http_request() {
    let dead = dead_port().await;
    let target = target_at(dead);
    let http = WebClient::new().expect("client");
    let notes = HealthNotes::new();
    let checks = Checks {
        http: &http,
        notes: &notes,
        own_version: "1.9.2",
    };
    assert!(!checks.health_check_service(&target).await);
    assert_eq!(checks.no_task_is_open(&target).await, None);
    assert_eq!(checks.web_ui_now(&target).await, WebUiNow::Gone);
}

#[tokio::test]
async fn the_state_of_the_port_is_up_gone_or_error() {
    let server = Scripted::start().await;
    let target = server.target();
    let http = WebClient::new().expect("client");
    let notes = HealthNotes::new();
    let checks = Checks {
        http: &http,
        notes: &notes,
        own_version: "1.9.2",
    };

    server.answer(200, r#"{"status":"ok","version":"1.8.0"}"#);
    assert_eq!(
        checks.web_ui_now(&target).await,
        WebUiNow::Up(json!("1.8.0"))
    );
    // Anything that answers 200 is up. Whether it is this service is another question.
    server.answer(200, "<html></html>");
    assert_eq!(checks.web_ui_now(&target).await, WebUiNow::Up(Value::Null));
    server.answer(500, "");
    assert_eq!(checks.web_ui_now(&target).await, WebUiNow::Error);
    server.answer(404, "");
    assert_eq!(checks.web_ui_now(&target).await, WebUiNow::Error);
    // A slow Web UI is not a Web UI that is gone.
    let mut slow = Canned::new(200, r#"{"status":"ok"}"#);
    slow.delay = Duration::from_secs(6);
    server.script(slow);
    assert_eq!(checks.web_ui_now(&target).await, WebUiNow::Error);
}

#[tokio::test]
async fn a_redirect_is_not_followed_by_a_check() {
    let server = Scripted::start().await;
    let target = server.target();
    let http = WebClient::new().expect("client");
    let notes = HealthNotes::new();
    let checks = Checks {
        http: &http,
        notes: &notes,
        own_version: "1.9.2",
    };
    let mut redirect = Canned::new(302, "");
    redirect
        .headers
        .push(("Location".to_owned(), "/elsewhere".to_owned()));
    server.script(redirect);
    assert!(!checks.health_check_service(&target).await);
    assert_eq!(checks.web_ui_now(&target).await, WebUiNow::Error);
    assert!(
        server
            .seen()
            .iter()
            .all(|request| request.path != "/elsewhere"),
        "the redirect was followed"
    );
}

#[tokio::test]
async fn the_update_posts_json_to_the_update_route_with_the_key_order_of_python() {
    let server = Scripted::start().await;
    server.answer(200, r#"{"status":"success"}"#);
    let http = WebClient::new().expect("client");
    let options = [json!("yes"), json!(" no "), json!("")];
    update_web_content(
        &http,
        &server.target(),
        "  Ship it?  ",
        Some(&options),
        Some("t-1"),
        240,
    )
    .await
    .expect("the update is accepted");
    let seen = server.seen();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].method, "POST");
    assert_eq!(seen[0].path, "/api/update");
    assert_eq!(
        String::from_utf8(seen[0].body.clone()).expect("text"),
        r#"{"prompt":"Ship it?","predefined_options":["yes","no"],"task_id":"t-1","auto_resubmit_timeout":240}"#
    );
}
