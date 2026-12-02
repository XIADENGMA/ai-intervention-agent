//! Replays `contract/vectors/notify_bark_pure.json.gz`: the address of a push as `httpx` reads
//! it, and the cut of secrets out of error texts of the Bark channel.

use ai_intervention_agent::notify::httpx_url;
use ai_intervention_agent::notify::providers::bark::sanitize_error_text;
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

/// What the transport is given for an address, in the shape of the recorded `out`.
fn request_view(url: &str) -> Value {
    let Ok(parsed) = httpx_url::parse(url) else {
        return json!({"error": true});
    };
    if parsed.scheme.is_empty() || parsed.host.is_empty() {
        return json!({"relative": true});
    }
    json!({
        "scheme": parsed.scheme,
        "host": parsed.host,
        "port": parsed.port,
        "netloc": parsed.netloc(),
        "raw_path": parsed.raw_path(),
        "authorization": parsed.basic_authorization(),
    })
}

#[test]
fn push_addresses_are_read_as_httpx_reads_them() {
    let data = vectors::load("notify_bark_pure").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "httpx_url") {
        let url = case["in"].as_str().expect("url");
        replay.check("httpx_url", &case["in"], &request_view(url), &case["out"]);
    }
    replay.finish("notify_bark_pure httpx_url");
}

#[test]
fn secrets_are_cut_out_of_error_texts_as_python_cuts_them() {
    let data = vectors::load("notify_bark_pure").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "sanitize") {
        let text = case["in"].as_str().expect("text");
        replay.check(
            "sanitize",
            &case["in"],
            &json!(sanitize_error_text(text)),
            &case["out"],
        );
    }
    replay.finish("notify_bark_pure sanitize");
}
