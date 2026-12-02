//! Replays `contract/vectors/mcp_env_logs.json`: the log lines that the environment overrides of
//! the Web UI address write.
//!
//! The warnings reach the info resource, so their text is part of what a client sees. The one
//! reader of the three variables is `config::env`, which the MCP settings and `--print-config`
//! share.

use std::sync::{Arc, Mutex, PoisonError};

use ai_intervention_agent::config::model::Config;
use ai_intervention_agent::mcp::settings::WebUiSettings;
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};

const MARK: &str = "环境变量";

type Lines = Arc<Mutex<Vec<(&'static str, String)>>>;

struct Capture(Lines);

#[derive(Default)]
struct Message(String);

impl Visit for Message {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.0 = format!("{value:?}");
        }
    }
}

impl<S: Subscriber> Layer<S> for Capture {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        let level = match *event.metadata().level() {
            Level::ERROR => "error",
            Level::WARN => "warning",
            Level::INFO => "info",
            Level::DEBUG => "debug",
            Level::TRACE => "trace",
        };
        let mut message = Message::default();
        event.record(&mut message);
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((level, message.0));
    }
}

fn config_of(input: &Value) -> Config {
    serde_json::from_value(json!({
        "web_ui": {
            "host": "10.9.9.9",
            "port": input["port"],
            "language": input["language"],
            "http_request_timeout": 30,
            "http_max_retries": 3,
            "http_retry_delay": 1.0,
            "external_base_url": "",
            "replace_older_web_ui": true,
        },
        "network_security": {"bind_interface": input["bind"], "trusted_hosts": []},
        "mdns": {"hostname": "ai.local"},
        "feedback": {"frontend_countdown": 240},
    }))
    .expect("typed config")
}

#[test]
fn override_log_lines_match_python() {
    let data = vectors::load("mcp_env_logs").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["cases"].as_array().expect("cases") {
        let input = &case["in"];
        let config = config_of(input);
        let env = input["env"].as_object().expect("env");
        let lookup = |name: &str| env.get(name).and_then(Value::as_str).map(str::to_owned);
        let lines: Lines = Arc::default();
        let subscriber = tracing_subscriber::registry().with(Capture(Arc::clone(&lines)));
        tracing::subscriber::with_default(subscriber, || {
            let _ = WebUiSettings::from_config(&config, &lookup);
        });
        let got: Vec<Value> = lines
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|(_, text)| text.contains(MARK))
            .map(|(level, text)| json!([level, text]))
            .collect();
        replay.check("env log lines", input, &Value::Array(got), &case["lines"]);
    }
    replay.finish("mcp_env_logs");
}
