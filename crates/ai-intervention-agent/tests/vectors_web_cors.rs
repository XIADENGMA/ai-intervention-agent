//! Replays `contract/vectors/web_cors.json.gz`, recorded from Flask-CORS with the origin list that
//! `WebFeedbackUI.__init__` builds.

use std::collections::HashMap;

use ai_intervention_agent::web::cors::{Cors, CorsRequest};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

#[test]
fn the_answers_are_the_headers_flask_cors_gave() {
    let data = vectors::load("web_cors").expect("load vectors");
    let mut replay = Replay::new();
    let mut lists: HashMap<(String, u16), Cors> = HashMap::new();
    for case in cases(&data, "answers") {
        let host = case["host"].as_str().expect("host").to_owned();
        let port = u16::try_from(case["port"].as_u64().expect("port")).expect("port");
        let cors = lists
            .entry((host.clone(), port))
            .or_insert_with(|| Cors::new(&host, port));
        let headers = cors.headers(&CorsRequest {
            method: case["method"].as_str().expect("method"),
            origin: case["origin"].as_str(),
            request_method: case["request_method"].as_str(),
            request_headers: case["request_headers"].as_str(),
            private_network: case["private_network"].as_str(),
        });
        let mut got: Vec<[String; 2]> = headers
            .into_iter()
            .map(|(name, value)| [name.to_lowercase(), value])
            .collect();
        got.sort();
        replay.check("flask_cors", case, &json!(got), &case["out"]);
    }
    replay.finish("web_cors answers");
}
