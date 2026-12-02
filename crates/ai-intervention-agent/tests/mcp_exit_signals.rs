//! The signal that the contract scenarios cannot pin.
//!
//! The Python server does not stop on SIGINT while its input is open: the thread that reads
//! stdin keeps the interpreter alive, and the recorder had to kill it. A scenario for it would
//! record that hang. The Rust server stops at once. This test holds it to that: it closes the
//! task that waits on the Web UI and exits with 0.

use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

mod oracle_peer;

use oracle_peer::{Fixture, http_client, runtime, wait_for_task};

fn line(value: &serde_json::Value) -> String {
    format!("{value}\n")
}

#[test]
fn sigint_closes_the_waiting_task_and_ends_the_server_with_zero() {
    let fixture = Fixture::start();
    let log = std::fs::File::create(fixture.server_log()).expect("server log");
    let mut child = Command::new(Fixture::binary())
        .env_clear()
        .envs(fixture.env())
        .current_dir(fixture.state())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::from(log))
        .spawn()
        .expect("spawn the server");

    let prompt = format!("Stopped by Ctrl-C ({})", std::process::id());
    let mut stdin = child.stdin.take().expect("stdin");
    for message in [
        serde_json::json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {"protocolVersion": "2025-11-25", "capabilities": {},
                       "clientInfo": {"name": "signals", "version": "1"}},
        }),
        serde_json::json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        serde_json::json!({
            "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": {"name": "interactive_feedback", "arguments": {"message": prompt}},
        }),
    ] {
        stdin
            .write_all(line(&message).as_bytes())
            .expect("write to the server");
    }
    stdin.flush().expect("flush");

    let runtime = runtime();
    let http = http_client();
    let base = fixture.web.base_url.clone();
    let task_id = runtime.block_on(wait_for_task(&http, &base, &prompt));

    let sent = Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .expect("run kill");
    assert!(sent.success(), "kill -INT failed: {sent}");

    let deadline = Instant::now() + Duration::from_secs(10);
    let status = loop {
        if let Some(status) = child.try_wait().expect("wait for the server") {
            break status;
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            panic!("the server did not stop on SIGINT\n{}", fixture.log_tail());
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(status.code(), Some(0), "{}", fixture.log_tail());
    drop(stdin);

    let reply = runtime
        .block_on(http.get(format!("{base}/api/tasks/{task_id}")).send())
        .expect("ask for the task");
    assert_eq!(reply.status(), 404, "the server closed the task");
}
