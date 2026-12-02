//! Replays `contract/vectors/web_cookie.json`, recorded from Werkzeug's cookie code.

use ai_intervention_agent::web::cookie::{http_date, parse_cookie, session_cookie_header};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

#[test]
fn a_cookie_header_is_read_as_werkzeug_reads_it() {
    let data = vectors::load("web_cookie").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "parse") {
        let pairs: Vec<Value> = parse_cookie(case["header"].as_str().expect("header"))
            .into_iter()
            .map(|(key, value)| json!([key, value]))
            .collect();
        replay.check("parse_cookie", case, &Value::Array(pairs), &case["out"]);
    }
    replay.finish("web_cookie parse");
}

#[test]
fn dates_are_written_as_http_dates() {
    let data = vectors::load("web_cookie").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "dates") {
        let got = http_date(case["unix"].as_f64().expect("unix"));
        replay.check("http_date", case, &json!(got), &case["out"]);
    }
    replay.finish("web_cookie dates");
}

#[test]
fn the_session_cookie_is_written_as_dump_cookie_writes_it() {
    let data = vectors::load("web_cookie").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "dump") {
        let got = session_cookie_header(
            case["name"].as_str().expect("name"),
            case["value"].as_str().expect("value"),
            2_592_000,
            case["secure"].as_bool().expect("secure"),
            case["now"].as_f64().expect("now"),
        );
        replay.check("dump_cookie", case, &json!(got), &case["out"]);
    }
    replay.finish("web_cookie dump");
}
