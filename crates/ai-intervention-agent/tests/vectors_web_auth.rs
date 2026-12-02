//! Replays `contract/vectors/web_auth.json.gz`, recorded from `web_ui_auth.py` and the token
//! cleaning of `config_modules/network_security.py`.

use std::sync::Arc;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::web::auth::{
    SignInFailures, clean_api_token, credentials_match, extract_presented_token, is_public_path,
    session_cookie_matches, session_cookie_name, session_cookie_value, token_matches,
    typed_token_matches,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

fn text(case: &Value, key: &str) -> String {
    case[key].as_str().expect("text").to_owned()
}

#[test]
fn public_paths_are_the_listed_files_and_prefixes() {
    let data = vectors::load("web_auth").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "public") {
        let got = is_public_path(&text(case, "path"));
        replay.check("is_public_path", case, &json!(got), &case["out"]);
    }
    replay.finish("web_auth public");
}

#[test]
fn the_presented_token_is_the_bearer_value_or_the_token_header() {
    let data = vectors::load("web_auth").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "presented") {
        let got = extract_presented_token(case["authorization"].as_str(), case["token"].as_str());
        replay.check("extract_presented_token", case, &json!(got), &case["out"]);
    }
    replay.finish("web_auth presented");
}

#[test]
fn tokens_match_only_by_their_bytes() {
    let data = vectors::load("web_auth").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "token") {
        let configured = text(case, "configured");
        let presented = text(case, "presented");
        replay.check(
            "token_matches",
            case,
            &json!(token_matches(&configured, &presented)),
            &case["header"],
        );
        replay.check(
            "typed_token_matches",
            case,
            &json!(typed_token_matches(&configured, &presented)),
            &case["typed"],
        );
    }
    replay.finish("web_auth token");
}

#[test]
fn the_session_cookie_is_a_keyed_hash() {
    let data = vectors::load("web_auth").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data["cookie"], "values") {
        let got = session_cookie_value(&text(case, "token"));
        replay.check("session_cookie_value", case, &json!(got), &case["out"]);
    }
    for case in cases(&data["cookie"], "matches") {
        let got = session_cookie_matches(&text(case, "token"), &text(case, "cookie"));
        replay.check("session_cookie_matches", case, &json!(got), &case["out"]);
    }
    for case in cases(&data["cookie"], "names") {
        let port = u16::try_from(case["port"].as_u64().expect("port")).expect("port");
        replay.check(
            "session_cookie_name",
            case,
            &json!(session_cookie_name(port)),
            &case["out"],
        );
    }
    replay.finish("web_auth cookie");
}

#[test]
fn a_header_token_or_a_cookie_is_enough() {
    let data = vectors::load("web_auth").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "credentials") {
        let got = credentials_match(
            &text(case, "configured"),
            &text(case, "header"),
            &text(case, "cookie"),
        );
        replay.check("credentials_match", case, &json!(got), &case["out"]);
    }
    replay.finish("web_auth credentials");
}

#[test]
fn the_configured_token_is_cleaned_like_the_config_does() {
    let data = vectors::load("web_auth").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "clean_token") {
        let got = clean_api_token(&text(case, "raw"));
        replay.check("_clean_api_token", case, &json!(got), &case["out"]);
    }
    replay.finish("web_auth clean_token");
}

#[test]
fn wrong_tokens_are_counted_per_client_in_a_sliding_window() {
    let data = vectors::load("web_auth").expect("load vectors");
    let mut replay = Replay::new();
    for script in cases(&data, "failures") {
        let clock = Arc::new(ManualClock::new(0.0));
        let table = SignInFailures::with_limits(
            usize::try_from(script["max_failures"].as_u64().expect("max_failures"))
                .expect("max_failures"),
            script["window"].as_f64().expect("window"),
            usize::try_from(script["max_tracked"].as_u64().expect("max_tracked"))
                .expect("max_tracked"),
            clock.clone(),
        );
        let mut waits = Vec::new();
        for step in script["steps"].as_array().expect("steps") {
            let op = step[0].as_str().expect("op");
            match op {
                "fail" => table.record_failure(step[1].as_str().expect("client")),
                "clear" => table.clear(step[1].as_str().expect("client")),
                "advance" => clock.advance(step[1].as_f64().expect("seconds")),
                "wait" => waits.push(json!(table.wait_seconds(step[1].as_str().expect("client")))),
                other => panic!("unknown step {other}"),
            }
        }
        replay.check(
            "SignInFailures",
            script,
            &Value::Array(waits),
            &script["out"],
        );
    }
    replay.finish("web_auth failures");
}
