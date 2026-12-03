//! Starting the real binary with the build that it holds inside.
//!
//! The binary has the folder `assets/wasm/` inside, as it was when the binary was built. A
//! checkout that has not run `cargo xtask build-ui` has an empty folder. Such a binary still
//! starts, and `GET /` answers a plain page that says what to run. The tests follow
//! `Build::embedded`, which reads the same folder, so that they hold with a build and without
//! one.

use std::net::TcpListener;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use ai_intervention_agent::assets::wasm::Build;
use tempfile::TempDir;

struct Started {
    child: Child,
    port: u16,
    home: TempDir,
}

impl Started {
    fn log(&self, name: &str) -> String {
        std::fs::read_to_string(self.home.path().join(name)).unwrap_or_default()
    }
}

impl Drop for Started {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .expect("a free port")
        .local_addr()
        .expect("an address")
        .port()
}

/// The binary on a free port, with a home of its own, and a variable of the environment if given.
fn start(variable: Option<(&str, &str)>) -> Started {
    let home = tempfile::tempdir().expect("a home");
    let port = free_port();
    let mut command = Command::new(env!("CARGO_BIN_EXE_ai-intervention-agent"));
    command
        .args(["web", "--host", "127.0.0.1", "--port", &port.to_string()])
        .args(["--prompt", "", "--predefined-options", ""])
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", home.path())
        .env("TMPDIR", home.path())
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::from(
            std::fs::File::create(home.path().join("out.log")).expect("a log"),
        ))
        .stderr(Stdio::from(
            std::fs::File::create(home.path().join("err.log")).expect("a log"),
        ));
    if let Some((name, value)) = variable {
        command.env(name, value);
    }
    let child = command.spawn().expect("the binary starts");
    Started { child, port, home }
}

/// Wait until the server answers, and fail when the process stops first.
async fn wait(started: &mut Started) {
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()
        .expect("a client");
    let url = format!("http://127.0.0.1:{}/api/health", started.port);
    let deadline = Instant::now() + Duration::from_secs(40);
    loop {
        if let Some(status) = started.child.try_wait().expect("the child can be asked") {
            panic!(
                "the server stopped with {:?}: {}",
                status.code(),
                started.log("err.log")
            );
        }
        if client.get(&url).send().await.is_ok() {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "no answer in 40 s: {}",
            started.log("err.log")
        );
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
}

async fn get(port: u16, target: &str, headers: &[(&str, &str)]) -> reqwest::Response {
    let client = reqwest::Client::builder()
        .no_proxy()
        .build()
        .expect("a client");
    let mut request = client.get(format!("http://127.0.0.1:{port}{target}"));
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    request.send().await.expect("an answer")
}

fn has_a_build() -> bool {
    Build::embedded().is_ok()
}

/// What a started binary answers, which depends only on whether it holds a build.
async fn check_the_page(started: &Started, label: &str) {
    let boot = get(started.port, "/static/js/wasm/boot.js", &[]).await;
    let page = get(started.port, "/", &[]).await;
    let csp = page.headers()["content-security-policy"]
        .to_str()
        .expect("text")
        .to_owned();
    if has_a_build() {
        assert_eq!(boot.status(), 200, "{label}");
        assert_eq!(
            boot.headers()["content-type"],
            "application/javascript; charset=utf-8",
            "{label}"
        );
        let module = get(started.port, "/static/js/wasm/app_bg.wasm", &[]).await;
        assert_eq!(module.headers()["content-type"], "application/wasm");
        assert_eq!(page.status(), 200, "{label}");
        assert!(csp.contains("'wasm-unsafe-eval'"), "{label}: {csp}");
        let html = page.text().await.expect("a page");
        assert!(html.contains("/static/js/wasm/boot.js?v="), "{label}");
    } else {
        assert_eq!(boot.status(), 404, "{label}");
        assert_eq!(page.status(), 503, "{label}");
        assert!(
            csp.starts_with("default-src 'self'; script-src 'self' 'nonce-"),
            "{label}: {csp}"
        );
        assert!(!csp.contains("wasm-unsafe-eval"), "{label}: {csp}");
        let html = page.text().await.expect("a page");
        assert!(html.contains("cargo xtask build-ui"), "{label}: {html}");
        assert!(!html.contains("/static/js/wasm/"), "{label}");
    }
    let health = get(started.port, "/api/health", &[]).await;
    assert_eq!(health.status(), 200, "{label}: the API works either way");
}

#[tokio::test]
async fn the_binary_starts_with_or_without_a_build_and_the_page_follows_the_folder_inside() {
    let mut started = start(None);
    wait(&mut started).await;
    check_the_page(&started, "no variable").await;
}

#[tokio::test]
async fn the_variable_of_the_old_switch_changes_nothing() {
    for value in ["0", "1", "off", "on"] {
        let mut started = start(Some(("AIIA_WASM_UI", value)));
        wait(&mut started).await;
        check_the_page(&started, &format!("AIIA_WASM_UI={value}")).await;
    }
}
