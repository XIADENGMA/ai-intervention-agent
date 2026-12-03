//! Starting the real binary with `AIIA_WASM_UI`.
//!
//! The binary has the folder `assets/wasm/` inside, as it was when the binary was built. A
//! checkout that has not run `cargo xtask build-ui` has an empty folder, and a server that is
//! asked for the WebAssembly page must then refuse to start. The tests follow `Build::embedded`,
//! which reads the same folder, so that they hold with a build and without one.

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

/// The binary on a free port, with a home of its own, and the variable of the switch if given.
fn start(switch: Option<&str>) -> Started {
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
    if let Some(value) = switch {
        command.env("AIIA_WASM_UI", value);
    }
    let child = command.spawn().expect("the binary starts");
    Started { child, port, home }
}

/// What a run of the binary came to within the time that a start may take.
enum Outcome {
    Exited(i32),
    Serving,
}

async fn wait(started: &mut Started) -> Outcome {
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()
        .expect("a client");
    let url = format!("http://127.0.0.1:{}/api/health", started.port);
    let deadline = Instant::now() + Duration::from_secs(40);
    loop {
        if let Some(status) = started.child.try_wait().expect("the child can be asked") {
            return Outcome::Exited(status.code().unwrap_or(-1));
        }
        if client.get(&url).send().await.is_ok() {
            return Outcome::Serving;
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

#[tokio::test]
async fn the_switch_on_follows_the_folder_that_the_binary_has_inside() {
    for word in ["1", "true", "YES", " On "] {
        let mut started = start(Some(word));
        match wait(&mut started).await {
            Outcome::Exited(code) => {
                assert!(
                    !has_a_build(),
                    "{word:?}: a build is inside and the start stopped"
                );
                let said = started.log("err.log");
                assert_eq!(code, 1, "{word:?}: {said}");
                assert!(
                    said.contains("run cargo xtask build-ui"),
                    "{word:?}: {said}"
                );
                assert!(said.contains("AIIA_WASM_UI"), "{word:?}: {said}");
                assert!(
                    !started.log("out.log").contains("Web UI listening"),
                    "{word:?}: a server that stops does not say that it listens"
                );
            }
            Outcome::Serving => {
                assert!(
                    has_a_build(),
                    "{word:?}: no build is inside and the server started"
                );
                let reply = get(started.port, "/static/js/wasm/boot.js", &[]).await;
                assert_eq!(reply.status(), 200, "{word:?}");
                assert_eq!(
                    reply.headers()["content-type"],
                    "application/javascript; charset=utf-8"
                );
                let module = get(started.port, "/static/js/wasm/app_bg.wasm", &[]).await;
                assert_eq!(module.headers()["content-type"], "application/wasm");
                let page = get(started.port, "/", &[]).await;
                assert!(
                    page.headers()["content-security-policy"]
                        .to_str()
                        .expect("text")
                        .contains("'wasm-unsafe-eval'")
                );
            }
        }
    }
}

#[tokio::test]
async fn any_other_value_and_no_value_start_without_a_build_and_without_the_route() {
    for switch in [
        None,
        Some(""),
        Some("0"),
        Some("false"),
        Some("off"),
        Some("2"),
    ] {
        let mut started = start(switch);
        match wait(&mut started).await {
            Outcome::Exited(code) => panic!(
                "{switch:?}: the server stopped with {code}: {}",
                started.log("err.log")
            ),
            Outcome::Serving => {
                let reply = get(started.port, "/static/js/wasm/boot.js", &[]).await;
                assert_eq!(reply.status(), 404, "{switch:?}");
                let page = get(started.port, "/", &[]).await;
                let csp = page.headers()["content-security-policy"]
                    .to_str()
                    .expect("text")
                    .to_owned();
                assert!(csp.starts_with("default-src 'self'; script-src 'self' 'nonce-"));
                assert!(!csp.contains("wasm-unsafe-eval"), "{switch:?}");
                let html = page.text().await.expect("a page");
                assert!(!html.contains("/static/js/wasm/"), "{switch:?}");
            }
        }
    }
}
