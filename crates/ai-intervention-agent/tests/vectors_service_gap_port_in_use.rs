//! Replays `contract/vectors/service_gap_port_in_use.json`: the `port_in_use` error of a start that
//! finds the port taken.
//!
//! Locks `tests/test_port_in_use_friendly_message.py` (9 cases). Python patches the port probe and
//! the health check to make the port taken and reads fragments of the message. Here a program
//! really holds the address, the start really probes it, and the text is compared whole with the
//! one that Python wrote for the same host. The fragments of the Python cases are asserted too,
//! so that a template that lost one of them cannot pass.
//!
//! - `test_port_in_use_raises_service_unavailable_error_with_code`: the error is of the kind
//!   `Unavailable` with the code `port_in_use`.
//! - `test_message_contains_host_and_port`, `test_message_contains_env_var_name`,
//!   `test_message_contains_config_toml_hint`, `test_message_contains_lsof_command_with_port` and
//!   `test_message_contains_troubleshooting_doc`: the fragments, and the whole text.
//! - `test_message_is_single_string_no_newline`: no new line, and the error carries one text.
//! - `test_ipv6_host_message_renders_as_is`: the hosts `::` and `::1` are in the vector and are
//!   held for real. A computer without IPv6 skips those two, and says so.
//! - The port that a message names is the one of the socket, and Python's vector checks that
//!   the port enters the text only by the substitution of `{port}`.

mod service_gap_support;
mod service_support;

use ai_intervention_agent::service::error::ErrorKind;
use ai_intervention_agent::service::version::own_version;
use aiia_contract::vectors;
use serde_json::Value;
use service_gap_support::program::Program;
use service_gap_support::{Rig, config_for};
use service_support::world::{FakeSpawner, Script};

fn load() -> Value {
    vectors::load("service_gap_port_in_use").expect("load the service_gap_port_in_use vectors")
}

/// A program that holds `host` and says something that is not the Web UI, or none when this
/// computer has no such address.
fn holder(host: &str) -> Option<Program> {
    if std::net::TcpListener::bind((host, 0)).is_err() {
        eprintln!("skipped {host}: this computer cannot bind it");
        return None;
    }
    Some(Program::start_at(
        host,
        0,
        200,
        br#"{"hello": "not a web ui"}"#.to_vec(),
        Some("application/json"),
    ))
}

#[tokio::test]
async fn the_message_of_a_taken_port_is_what_python_writes() {
    let data = load();
    let cases = data["cases"].as_array().expect("a list of cases");
    assert!(cases.len() >= 4, "the vector holds the hosts");
    let mut held = 0;
    for case in cases {
        let host = case["host"].as_str().expect("a host");
        let template = case["template"].as_str().expect("a template");
        let Some(program) = holder(host) else {
            continue;
        };
        held += 1;
        let port = program.port;
        let spawner = FakeSpawner::new(Script::serve(own_version()));
        let rig = Rig::new(
            config_for(port, host, false),
            own_version(),
            &spawner,
            |_| {},
        );

        let error = rig.start().await.expect_err("the port is taken");

        let message = &error.message;
        assert_eq!(error.kind, ErrorKind::Unavailable, "{host}");
        assert_eq!(case["class"], "ServiceUnavailableError");
        assert_eq!(error.code, case["code"].as_str().expect("a code"), "{host}");
        assert_eq!(
            *message,
            template.replace("{port}", &port.to_string()),
            "{host}"
        );
        assert!(message.contains(&format!("{host}:{port}")), "{message}");
        assert!(
            message.contains("AI_INTERVENTION_AGENT_WEB_UI_PORT"),
            "{message}"
        );
        assert!(message.contains("config.toml"), "{message}");
        assert!(
            message.contains(&format!("lsof -nP -iTCP:{port} -sTCP:LISTEN")),
            "{message}"
        );
        assert!(message.contains("docs/troubleshooting.md"), "{message}");
        assert!(!message.contains('\n'), "{message}");
        assert_eq!(case["args"], 1, "one text, as `exc.args[0]` reads it");
        assert!(
            spawner.launched().is_empty(),
            "nothing was spawned for {host}"
        );
    }
    assert!(held >= 2, "at least the IPv4 hosts were held");
}
