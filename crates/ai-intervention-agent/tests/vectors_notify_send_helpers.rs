//! Replays `contract/vectors/notify_send_helpers.json`, recorded from `notification.py` and
//! `server_config.py`.

use ai_intervention_agent::config::{BoolOrText, Config};
use ai_intervention_agent::pycompat::float_repr;
use ai_intervention_agent::web::routes::notify::base_url::resolve_external_base_url;
use ai_intervention_agent::web::routes::notify::helpers::{FloatError, float_even_when_too_big};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

fn text(case: &Value, key: &str) -> String {
    case["in"][key]
        .as_str()
        .unwrap_or_else(|| panic!("{key} is not text"))
        .to_owned()
}

fn config_of(case: &Value) -> Config {
    let mut config = Config::default();
    config.web_ui.external_base_url = text(case, "external_base_url");
    config.web_ui.port = case["in"]["port"].as_i64().expect("port");
    config.network_security.bind_interface = text(case, "bind_interface");
    config.mdns.enabled = match &case["in"]["mdns_enabled"] {
        Value::Bool(flag) => BoolOrText::Bool(*flag),
        Value::String(word) => BoolOrText::Text(word.clone()),
        other => panic!("mdns_enabled {other} is neither a flag nor text"),
    };
    config.mdns.hostname = text(case, "mdns_hostname");
    config
}

#[test]
fn a_float_is_read_as_python_reads_it() {
    let data = vectors::load("notify_send_helpers").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "float") {
        let got = match float_even_when_too_big(&case["value"]) {
            Ok(number) => json!({ "ok": float_repr(number) }),
            Err(FloatError::Type) => json!({ "error": "TypeError" }),
            Err(FloatError::Value) => json!({ "error": "ValueError" }),
        };
        replay.check(
            "_float_even_when_too_big",
            &case["value"],
            &got,
            &case["out"],
        );
    }
    replay.finish("notify_send_helpers float");
}

#[test]
fn the_base_url_is_the_one_python_works_out() {
    let data = vectors::load("notify_send_helpers").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "base_url") {
        let got = Value::from(resolve_external_base_url(&config_of(case)));
        replay.check("resolve_external_base_url", &case["in"], &got, &case["out"]);
    }
    replay.finish("notify_send_helpers base_url");
}
