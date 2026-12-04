//! The managed provider against a Web UI that no operating system knows.
//!
//! The fake Web UI answers the routes that the manager uses and runs in a thread of its own, so
//! that stopping it closes its port. The fake spawner turns a command line of the manager into one
//! of these, or into a process that ends at once, never listens or cannot be started. Every wait
//! of the manager is a tenth of what the Python code uses.

mod service_support;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use ai_intervention_agent::clock::SystemClock;
use ai_intervention_agent::config::{Config, ConfigHandle};
use ai_intervention_agent::mcp::web_client::WebClient;
use ai_intervention_agent::mcp::webui::{EnvLookup, WebUiProvider};
use ai_intervention_agent::service::keeper::{LeaseKeeper, TokenSource};
use ai_intervention_agent::service::manager::{ManagedWebUi, Parts, Timing};
use ai_intervention_agent::service::spawn::{Detach, WebUiCommand};
use ai_intervention_agent::service::version::own_version;
use futures_util::FutureExt;
use serde_json::{Value, json};
use service_support::world::{FakeSpawner, Script, Web, free_port};
use service_support::{MANAGER, Scripted, capture_lines, taken};

fn timing() -> Timing {
    Timing::default().divided_by(10)
}

fn keeper() -> LeaseKeeper {
    let token: TokenSource = Arc::new(String::new);
    LeaseKeeper::with_options(token, Duration::from_millis(50), None).expect("keeper")
}

fn manager_in(
    dir: &Path,
    port: u16,
    spawner: &Arc<FakeSpawner>,
    tweak: impl FnOnce(&mut Config),
) -> ManagedWebUi {
    let mut config = Config::default();
    config.web_ui.port = i64::from(port);
    config.network_security.bind_interface = "127.0.0.1".to_owned();
    tweak(&mut config);
    let env: EnvLookup = Arc::new(|_| None);
    ManagedWebUi::new(Parts {
        config: Arc::new(ConfigHandle::new(config)),
        env,
        http: WebClient::new().expect("client"),
        lease: keeper(),
        command: WebUiCommand {
            program: PathBuf::from("/fake/ai-intervention-agent"),
            leading: vec![OsString::from("web")],
        },
        spawner: Arc::clone(spawner) as Arc<_>,
        clock: Arc::new(SystemClock::new()),
        timing: timing(),
        data_dir: dir.to_path_buf(),
        config_file: Some(dir.join("config.toml")),
    })
}

fn texts(lines: &Value, level: &str) -> Vec<String> {
    lines
        .as_array()
        .expect("lines")
        .iter()
        .filter(|line| line[0] == level)
        .map(|line| line[1].as_str().expect("text").to_owned())
        .collect()
}

fn said(lines: &Value, level: &str, text: &str) -> bool {
    texts(lines, level).iter().any(|line| line == text)
}

fn said_with(lines: &Value, level: &str, part: &str) -> bool {
    texts(lines, level).iter().any(|line| line.contains(part))
}

async fn wait_until(mut done: impl FnMut() -> bool) {
    for _ in 0..300 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the condition did not come true in three seconds");
}

fn name_of(port: u16) -> String {
    format!("web_ui_127.0.0.1_{port}")
}

// ------------------------------------------------------------------------------ starting

#[tokio::test]
async fn starts_a_web_ui_when_none_runs() {
    let port = free_port();
    let spawner = FakeSpawner::new(Script::serve(own_version()));
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = manager_in(dir.path(), port, &spawner, |_| {});
    let (lines, _guard) = capture_lines(&[MANAGER]);

    let target = manager.ensure_running().await.expect("a web ui");
    assert_eq!(target.base_url, format!("http://127.0.0.1:{port}"));

    let launched = spawner.launched();
    assert_eq!(launched.len(), 1);
    let one = &launched[0];
    assert_eq!(one.program, PathBuf::from("/fake/ai-intervention-agent"));
    assert_eq!(one.args.first().map(String::as_str), Some("web"));
    assert_eq!(one.flag("--host"), Some("127.0.0.1"));
    assert_eq!(one.flag("--port"), Some(port.to_string().as_str()));
    assert_eq!(one.flag("--prompt"), Some(""));
    assert_eq!(one.flag("--predefined-options"), Some(""));
    assert_eq!(
        one.args.last().map(String::as_str),
        Some("--exit-when-unused")
    );
    assert!(one.env.contains(&(
        "PYTHONIOENCODING".to_owned(),
        "utf-8:backslashreplace".to_owned()
    )));
    assert!(one.has_log);
    assert_eq!(one.detach, Detach::current());
    assert!(dir.path().join("logs").join("web_ui.log").is_file());

    let web = Arc::clone(&spawner.webs()[0]);
    wait_until(|| web.leases() == 1).await;

    let seen = taken(&lines);
    let info = texts(&seen, "info");
    assert_eq!(info.len(), 6, "{info:#?}");
    assert_eq!(info[0], "Web UI 未运行，正在启动...");
    assert_eq!(
        info[1],
        format!(
            "Web UI 子进程日志将写入: {}",
            dir.path().join("logs").join("web_ui.log").display()
        )
    );
    assert!(
        info[2].starts_with(&format!(
            "启动 Web 服务进程: /fake/ai-intervention-agent web --prompt  --predefined-options  --host 127.0.0.1 --port {port} "
        )),
        "{}",
        info[2]
    );
    assert!(info[2].ends_with("--exit-when-unused"), "{}", info[2]);
    assert_eq!(info[3], "Web 服务进程已启动，PID: 40000");
    assert_eq!(
        info[4],
        format!("已注册服务进程: {} (PID: 40000)", name_of(port))
    );
    assert!(
        info[5].starts_with(&format!("🌐 Web服务已启动: http://127.0.0.1:{port}（")),
        "{}",
        info[5]
    );

    let status = manager.status().await;
    assert_eq!(status.len(), 1);
    assert_eq!(status[0].name, name_of(port));
    assert_eq!(status[0].pid, 40_000);
    assert!(status[0].running);
    assert_eq!(
        (status[0].host.as_str(), status[0].port),
        ("127.0.0.1", i64::from(port))
    );
}

#[tokio::test]
async fn uses_a_web_ui_that_runs_and_takes_a_lease_on_it() {
    let port = free_port();
    let web = Web::start(port, Some(own_version()), true).expect("web ui");
    let spawner = FakeSpawner::new(Script::Exit(1));
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = manager_in(dir.path(), port, &spawner, |_| {});
    let (lines, _guard) = capture_lines(&[MANAGER]);

    manager.ensure_running().await.expect("a web ui");

    assert!(spawner.launched().is_empty());
    wait_until(|| web.leases() == 1).await;
    let seen = taken(&lines);
    assert!(said(&seen, "debug", "Web UI 已经在运行"), "{seen}");
    assert!(texts(&seen, "info").is_empty(), "{seen}");
    assert!(manager.status().await.is_empty());
}

#[tokio::test]
async fn a_second_call_finds_the_web_ui_that_the_first_one_started() {
    let port = free_port();
    let spawner = FakeSpawner::new(Script::serve(own_version()));
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = manager_in(dir.path(), port, &spawner, |_| {});

    manager.ensure_running().await.expect("first");
    manager.ensure_running().await.expect("second");

    assert_eq!(spawner.launched().len(), 1);
    assert_eq!(manager.status().await.len(), 1);
}

#[tokio::test]
async fn calls_at_the_same_time_start_one_web_ui() {
    let port = free_port();
    let spawner = FakeSpawner::new(Script::serve(own_version()));
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = Arc::new(manager_in(dir.path(), port, &spawner, |_| {}));
    let (lines, _guard) = capture_lines(&[MANAGER]);

    let calls: Vec<_> = (0..6)
        .map(|_| {
            let manager = Arc::clone(&manager);
            tokio::spawn(async move { manager.ensure_running().await })
        })
        .collect();
    for call in calls {
        call.await.expect("joined").expect("a web ui");
    }

    assert_eq!(spawner.launched().len(), 1);
    let seen = taken(&lines);
    assert_eq!(
        texts(&seen, "info")
            .iter()
            .filter(|line| line.starts_with("启动 Web 服务进程"))
            .count(),
        1
    );
}

#[tokio::test]
async fn two_providers_of_one_user_start_one_web_ui_between_them() {
    let port = free_port();
    let dir = tempfile::tempdir().expect("temp dir");
    let first_spawner = FakeSpawner::new(Script::serve(own_version()));
    // A process that would start a second Web UI ends at once, so that a second start shows.
    let second_spawner = FakeSpawner::new(Script::Exit(7));
    let first = manager_in(dir.path(), port, &first_spawner, |_| {});
    let second = manager_in(dir.path(), port, &second_spawner, |_| {});

    let (one, two) = tokio::join!(first.ensure_running(), second.ensure_running());
    one.expect("first");
    two.expect("second");

    assert_eq!(
        first_spawner.launched().len() + second_spawner.launched().len(),
        1
    );
    assert_eq!(first_spawner.webs().len() + second_spawner.webs().len(), 1);
}

#[tokio::test]
async fn a_start_that_the_caller_gave_up_on_still_ends() {
    let port = free_port();
    let spawner = FakeSpawner::new(Script::serve(own_version()));
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = manager_in(dir.path(), port, &spawner, |_| {});

    // One poll starts the work, and dropping the call is the caller giving up. A timer of a
    // millisecond would race the start: on a fast machine the whole start fits into it, and the
    // test failed on Linux for that reason.
    let call = manager.ensure_running().now_or_never();
    assert!(call.is_none(), "the call cannot be done at its first poll");

    wait_until(|| !spawner.webs().is_empty()).await;
    let web = Arc::clone(&spawner.webs()[0]);
    wait_until(|| web.leases() == 1).await;
    assert_eq!(manager.status().await.len(), 1);
}

#[tokio::test]
async fn a_port_that_is_out_of_range_is_a_value_error() {
    let spawner = FakeSpawner::new(Script::Exit(1));
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = manager_in(dir.path(), 1, &spawner, |config| {
        config.web_ui.port = 70_000;
    });
    let error = manager.ensure_running().await.expect_err("range");
    assert_eq!(error.class, Some("ValueError"));
    assert!(spawner.launched().is_empty());
    assert_eq!(manager.target().expect_err("range"), error);
}

// --------------------------------------------------------------------------- start failures

#[tokio::test]
async fn a_foreign_program_on_the_port_is_a_port_in_use_error() {
    let foreign = Scripted::start().await;
    foreign.answer(200, "<html>It's alive</html>");
    let spawner = FakeSpawner::new(Script::Exit(1));
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = manager_in(dir.path(), foreign.port, &spawner, |_| {});
    let (lines, _guard) = capture_lines(&[MANAGER]);

    let error = manager.ensure_running().await.expect_err("foreign");

    assert!(
        error.message.starts_with(&format!(
            "端口 127.0.0.1:{} 已被占用（health-check 未识别为本服务）。",
            foreign.port
        )),
        "{}",
        error.message
    );
    assert!(spawner.launched().is_empty());
    let seen = taken(&lines);
    assert!(said_with(&seen, "error", "已被占用"), "{seen}");
    assert!(said_with(&seen, "warning", "不是本服务的"), "{seen}");
}

#[tokio::test]
async fn a_program_that_is_not_there_is_file_not_found() {
    let port = free_port();
    let spawner = FakeSpawner::new(Script::Fail(2));
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = manager_in(dir.path(), port, &spawner, |_| {});
    let (lines, _guard) = capture_lines(&[MANAGER]);

    let error = manager.ensure_running().await.expect_err("not found");

    let text = "[Errno 2] No such file or directory: '/fake/ai-intervention-agent'";
    assert_eq!(
        error.message,
        format!("无法启动 Web 服务，文件未找到: {text}")
    );
    let seen = taken(&lines);
    assert!(
        said(
            &seen,
            "error",
            &format!("Web UI 的可执行文件或脚本未找到: {text}")
        ),
        "{seen}"
    );
    assert!(manager.status().await.is_empty());
}

#[tokio::test]
async fn a_program_that_may_not_run_is_permission_denied() {
    let port = free_port();
    let spawner = FakeSpawner::new(Script::Fail(13));
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = manager_in(dir.path(), port, &spawner, |_| {});
    let error = manager.ensure_running().await.expect_err("denied");
    assert_eq!(
        error.message,
        "权限不足，无法启动 Web 服务: [Errno 13] Permission denied: '/fake/ai-intervention-agent'"
    );
}

#[tokio::test]
async fn any_other_start_error_is_start_failed() {
    let port = free_port();
    let spawner = FakeSpawner::new(Script::Fail(8));
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = manager_in(dir.path(), port, &spawner, |_| {});
    let (lines, _guard) = capture_lines(&[MANAGER]);

    let error = manager.ensure_running().await.expect_err("failed");

    assert!(
        error.message.starts_with("启动 Web 服务失败: [Errno 8] "),
        "{}",
        error.message
    );
    assert!(
        error.message.ends_with(": '/fake/ai-intervention-agent'"),
        "{}",
        error.message
    );
    let seen = taken(&lines);
    assert!(
        said_with(&seen, "error", "启动服务进程时出错: [Errno 8] "),
        "{seen}"
    );
}

#[tokio::test]
async fn a_start_error_is_forgiven_when_a_web_ui_answers_after_all() {
    let port = free_port();
    let spawner = FakeSpawner::new(Script::FailAfterServing(8));
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = manager_in(dir.path(), port, &spawner, |_| {});
    let (lines, _guard) = capture_lines(&[MANAGER]);

    manager
        .ensure_running()
        .await
        .expect("the other web ui is used");

    let seen = taken(&lines);
    assert!(
        said(&seen, "info", "服务已经在运行，继续使用现有服务"),
        "{seen}"
    );
    assert!(manager.status().await.is_empty());
}

#[tokio::test]
async fn a_process_that_ends_at_once_is_process_exited() {
    let port = free_port();
    let spawner = FakeSpawner::new(Script::Exit(3));
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = manager_in(dir.path(), port, &spawner, |_| {});
    let (lines, _guard) = capture_lines(&[MANAGER]);

    let started = std::time::Instant::now();
    let error = manager.ensure_running().await.expect_err("exited");

    assert!(
        started.elapsed() < Duration::from_millis(1000),
        "it did not wait for the end"
    );
    assert_eq!(
        error.message,
        format!(
            "Web 服务进程启动后退出了（退出码 3），没有开始监听端口 {port}。原因写在它的日志里：{}",
            dir.path().join("logs").join("web_ui.log").display()
        )
    );
    assert!(manager.status().await.is_empty());
    let seen = taken(&lines);
    assert!(
        said(&seen, "debug", &format!("进程 {} 已经结束", name_of(port))),
        "{seen}"
    );
}

#[tokio::test]
async fn a_process_that_ended_is_forgiven_when_another_web_ui_answers() {
    let port = free_port();
    let spawner = FakeSpawner::new(Script::ServeAfterFirstPoll(1));
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = manager_in(dir.path(), port, &spawner, |_| {});
    let (lines, _guard) = capture_lines(&[MANAGER]);

    manager
        .ensure_running()
        .await
        .expect("the other web ui is used");

    let seen = taken(&lines);
    assert!(
        said(
            &seen,
            "info",
            &format!(
                "Web 服务进程已退出（退出码 1），但端口 {port} 上已有本服务在运行（另一个 MCP 进程起的），继续使用它"
            )
        ),
        "{seen}"
    );
    // The process stays in the registry, as in Python, and the cleanup at the end finds it ended.
    let status = manager.status().await;
    assert_eq!(status.len(), 1);
    assert!(!status[0].running);
}

#[tokio::test]
async fn a_process_that_never_listens_is_a_start_timeout_and_is_stopped() {
    let port = free_port();
    let spawner = FakeSpawner::new(Script::Hang { term_ends_it: true });
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = manager_in(dir.path(), port, &spawner, |_| {});
    let (lines, _guard) = capture_lines(&[MANAGER]);

    let error = manager.ensure_running().await.expect_err("timeout");

    assert_eq!(
        error.message,
        format!("Web 服务启动超时 (1.5秒)，请检查端口 {port} 是否被占用")
    );
    assert!(manager.status().await.is_empty());
    let seen = taken(&lines);
    assert!(
        said(&seen, "info", &format!("服务进程 {} 已关闭", name_of(port))),
        "{seen}"
    );
    assert!(
        said_with(&seen, "debug", "等待服务启动... (0.0s)"),
        "{seen}"
    );
}

// ---------------------------------------------------------------------------- terminating

#[tokio::test]
async fn a_process_that_ignores_sigterm_is_killed() {
    let port = free_port();
    let spawner = FakeSpawner::new(Script::Hang {
        term_ends_it: false,
    });
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = manager_in(dir.path(), port, &spawner, |_| {});
    let (lines, _guard) = capture_lines(&[MANAGER]);

    let error = manager.ensure_running().await.expect_err("timeout");
    assert!(
        error.message.starts_with("Web 服务启动超时"),
        "{}",
        error.message
    );

    let seen = taken(&lines);
    let name = name_of(port);
    assert!(
        said(&seen, "warning", &format!("服务进程 {name} 关闭超时")),
        "{seen}"
    );
    assert!(
        said(&seen, "warning", &format!("强制终止服务进程: {name}")),
        "{seen}"
    );
    assert!(
        said(&seen, "info", &format!("服务进程 {name} 已强制终止")),
        "{seen}"
    );
    assert!(manager.status().await.is_empty());
}

#[tokio::test]
async fn terminating_an_unknown_name_is_a_success_that_does_nothing() {
    let spawner = FakeSpawner::new(Script::Exit(1));
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = manager_in(dir.path(), free_port(), &spawner, |_| {});
    assert!(manager.terminate_process("web_ui_nowhere_1").await);
    manager.forget_process("web_ui_nowhere_1");
}

// ----------------------------------------------------------------------------- replacing

fn old_web(port: u16, version: &str) -> Arc<Web> {
    Web::start(port, Some(version), false).expect("old web ui")
}

#[tokio::test]
async fn an_older_web_ui_that_nobody_uses_is_replaced() {
    let port = free_port();
    let old = old_web(port, "0.0.1");
    let spawner = FakeSpawner::new(Script::serve(own_version()));
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = manager_in(dir.path(), port, &spawner, |_| {});
    let (lines, _guard) = capture_lines(&[MANAGER]);

    manager.ensure_running().await.expect("the new web ui");

    assert_eq!(old.count("POST /api/close"), 1);
    assert_eq!(old.count("GET /api/tasks"), 1);
    assert_eq!(old.exited(), Some(0));
    assert_eq!(spawner.launched().len(), 1);
    let fresh = Arc::clone(&spawner.webs()[0]);
    assert_eq!(
        *fresh.version.lock().expect("lock"),
        Some(own_version().to_owned())
    );
    let seen = taken(&lines);
    assert!(
        said(
            &seen,
            "info",
            &format!(
                "端口 {port} 上的 Web UI 是 0.0.1 版，比本 MCP 服务的 {} 版旧，也没有任务在用它：停掉它，换成当前版本",
                own_version()
            )
        ),
        "{seen}"
    );
    assert!(
        said(
            &seen,
            "info",
            &format!("旧版 Web UI（0.0.1）已退出，端口 {port} 已空出来")
        ),
        "{seen}"
    );
    assert!(said(&seen, "info", "Web UI 未运行，正在启动..."), "{seen}");
}

#[tokio::test]
async fn an_older_web_ui_that_holds_a_task_is_kept_for_now() {
    let port = free_port();
    let old = old_web(port, "0.0.1");
    old.open_tasks.store(1, std::sync::atomic::Ordering::SeqCst);
    let spawner = FakeSpawner::new(Script::serve(own_version()));
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = manager_in(dir.path(), port, &spawner, |_| {});
    let (lines, _guard) = capture_lines(&[MANAGER]);

    manager
        .ensure_running()
        .await
        .expect("the old web ui is used");

    assert_eq!(old.count("POST /api/close"), 0);
    assert!(spawner.launched().is_empty());
    assert!(old.exited().is_none());
    let seen = taken(&lines);
    let warnings = texts(&seen, "warning");
    assert_eq!(warnings.len(), 1, "{seen}");
    assert!(warnings[0].contains("0.0.1"), "{}", warnings[0]);
    assert!(warnings[0].contains("还有任务没处理完"), "{}", warnings[0]);
    wait_until(|| old.leases() == 1).await;
}

#[tokio::test]
async fn an_older_web_ui_stays_when_replacing_is_switched_off() {
    let port = free_port();
    let old = old_web(port, "0.0.1");
    let spawner = FakeSpawner::new(Script::serve(own_version()));
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = manager_in(dir.path(), port, &spawner, |config| {
        config.web_ui.replace_older_web_ui = false;
    });
    let (lines, _guard) = capture_lines(&[MANAGER]);

    manager
        .ensure_running()
        .await
        .expect("the old web ui is used");

    assert_eq!(old.count("POST /api/close"), 0);
    assert!(spawner.launched().is_empty());
    let seen = taken(&lines);
    let warnings = texts(&seen, "warning");
    assert_eq!(warnings.len(), 1, "{seen}");
    assert!(
        warnings[0].contains("web_ui.replace_older_web_ui 是 false"),
        "{}",
        warnings[0]
    );
}

#[tokio::test]
async fn an_older_web_ui_that_refuses_to_close_is_asked_once() {
    let port = free_port();
    let old = old_web(port, "0.0.1");
    old.accept_close
        .store(false, std::sync::atomic::Ordering::SeqCst);
    let spawner = FakeSpawner::new(Script::serve(own_version()));
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = manager_in(dir.path(), port, &spawner, |_| {});
    let (lines, _guard) = capture_lines(&[MANAGER]);

    manager.ensure_running().await.expect("first");
    manager.ensure_running().await.expect("second");

    assert_eq!(old.count("POST /api/close"), 1);
    assert!(spawner.launched().is_empty());
    let seen = taken(&lines);
    assert!(
        said(
            &seen,
            "warning",
            "旧版 Web UI（0.0.1）拒绝了停止请求（HTTP 403），继续使用它"
        ),
        "{seen}"
    );
}

#[tokio::test]
async fn an_older_web_ui_that_does_not_go_away_is_kept() {
    let port = free_port();
    let old = old_web(port, "0.0.1");
    // It says yes to the request and goes on running.
    old.exit_on_close
        .store(false, std::sync::atomic::Ordering::SeqCst);
    let spawner = FakeSpawner::new(Script::serve(own_version()));
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = manager_in(dir.path(), port, &spawner, |_| {});
    let (lines, _guard) = capture_lines(&[MANAGER]);

    manager
        .ensure_running()
        .await
        .expect("the old web ui is used");

    assert_eq!(old.count("POST /api/close"), 1);
    assert!(spawner.launched().is_empty());
    let seen = taken(&lines);
    assert!(
        said(
            &seen,
            "warning",
            &format!("旧版 Web UI（0.0.1）在 1 秒内没有退出，端口 {port} 仍被它占着，继续使用它")
        ),
        "{seen}"
    );
}

#[tokio::test]
async fn a_web_ui_that_is_gone_before_the_close_counts_as_replaced() {
    // The old Web UI answers the health check of the manager, and is gone when the manager
    // looks again, as when another call replaced it in the meantime.
    let port = free_port();
    let old = old_web(port, "0.0.1");
    let spawner = FakeSpawner::new(Script::serve(own_version()));
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = manager_in(dir.path(), port, &spawner, |_| {});
    old.stop(0);
    wait_until(|| old.exited().is_some()).await;

    manager.ensure_running().await.expect("a fresh web ui");

    assert_eq!(old.count("POST /api/close"), 0);
    assert_eq!(spawner.launched().len(), 1);
}

// ------------------------------------------------------------------------------ cleaning up

#[tokio::test]
async fn the_web_ui_that_this_process_started_is_stopped_at_the_end() {
    let port = free_port();
    let spawner = FakeSpawner::new(Script::Serve {
        version: Some(own_version().to_owned()),
        exit_when_unused: false,
    });
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = manager_in(dir.path(), port, &spawner, |_| {});
    manager.ensure_running().await.expect("a web ui");
    let web = Arc::clone(&spawner.webs()[0]);
    wait_until(|| web.leases() == 1).await;
    let (lines, _guard) = capture_lines(&[MANAGER]);

    let answer = manager.release_lease().await.expect("an answer");
    assert_eq!(answer["leases"], json!(0));
    manager.cleanup().await;

    assert_eq!(web.exited(), Some(-15));
    assert!(manager.status().await.is_empty());
    let seen = taken(&lines);
    let name = name_of(port);
    let info = texts(&seen, "info");
    assert_eq!(
        info,
        vec![
            "开始清理所有服务进程...".to_owned(),
            format!("正在终止服务进程: {name} (PID: 40000)"),
            format!("服务进程 {name} 已关闭"),
            "所有服务进程清理完成".to_owned(),
        ]
    );
    assert!(
        said(&seen, "debug", &format!("端口 127.0.0.1:{port} 已释放")),
        "{seen}"
    );
}

#[tokio::test]
async fn the_web_ui_stays_while_another_process_holds_a_lease() {
    let port = free_port();
    let spawner = FakeSpawner::new(Script::serve(own_version()));
    let dir = tempfile::tempdir().expect("temp dir");
    let starter = manager_in(dir.path(), port, &spawner, |_| {});
    let target = starter.ensure_running().await.expect("a web ui");
    let web = Arc::clone(&spawner.webs()[0]);

    // The second MCP process finds it and takes a lease of its own.
    let other = keeper();
    other.keep(&target);
    wait_until(|| web.leases() == 2).await;
    let (lines, _guard) = capture_lines(&[MANAGER]);

    let answer = starter.release_lease().await.expect("an answer");
    assert_eq!(answer["leases"], json!(1));
    starter.cleanup().await;

    // The first process is gone from the registry, and its Web UI still runs.
    assert!(starter.status().await.is_empty());
    assert!(web.exited().is_none());
    assert_eq!(web.count("POST /api/lease/release"), 1);
    let seen = taken(&lines);
    let name = name_of(port);
    assert!(
        said(
            &seen,
            "info",
            &format!("还有 1 个 MCP 进程在用 Web UI，保留它: {name}")
        ),
        "{seen}"
    );
    assert!(!said_with(&seen, "info", "正在终止服务进程"), "{seen}");

    // The last holder leaves, and the Web UI ends by itself.
    let last = other.release().await.expect("an answer");
    assert_eq!(last["exiting"], json!(true));
    wait_until(|| web.exited().is_some()).await;
}

#[tokio::test]
async fn a_process_that_only_used_a_web_ui_has_nothing_to_clean() {
    let port = free_port();
    let web = Web::start(port, Some(own_version()), true).expect("web ui");
    let spawner = FakeSpawner::new(Script::Exit(1));
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = manager_in(dir.path(), port, &spawner, |_| {});
    manager.ensure_running().await.expect("a web ui");
    wait_until(|| web.leases() == 1).await;
    let (lines, _guard) = capture_lines(&[MANAGER]);

    manager.release_lease().await.expect("an answer");
    manager.cleanup().await;

    let seen = taken(&lines);
    assert!(said(&seen, "debug", "没有需要清理的进程"), "{seen}");
    assert!(said(&seen, "info", "所有服务进程清理完成"), "{seen}");
    assert_eq!(web.leases(), 0);
    assert!(web.exited().is_none() || web.exited() == Some(0));
}

#[tokio::test]
async fn cleanup_gives_the_lease_back_when_nobody_did() {
    let port = free_port();
    let spawner = FakeSpawner::new(Script::Serve {
        version: Some(own_version().to_owned()),
        exit_when_unused: false,
    });
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = manager_in(dir.path(), port, &spawner, |_| {});
    manager.ensure_running().await.expect("a web ui");
    let web = Arc::clone(&spawner.webs()[0]);
    wait_until(|| web.leases() == 1).await;

    manager.cleanup().await;

    assert_eq!(web.count("POST /api/lease/release"), 1);
    assert_eq!(web.exited(), Some(-15));
}

#[tokio::test]
async fn a_process_that_ended_by_itself_is_cleaned_without_a_signal() {
    let port = free_port();
    let spawner = FakeSpawner::new(Script::serve(own_version()));
    let dir = tempfile::tempdir().expect("temp dir");
    let manager = manager_in(dir.path(), port, &spawner, |_| {});
    manager.ensure_running().await.expect("a web ui");
    let web = Arc::clone(&spawner.webs()[0]);
    wait_until(|| web.leases() == 1).await;
    web.stop(5);
    wait_until(|| web.exited().is_some()).await;
    let (lines, _guard) = capture_lines(&[MANAGER]);

    manager.cleanup().await;

    let seen = taken(&lines);
    assert!(
        said(&seen, "debug", &format!("进程 {} 已经结束", name_of(port))),
        "{seen}"
    );
    assert_eq!(web.exited(), Some(5));
}
