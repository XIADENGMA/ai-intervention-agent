//! Replays `contract/vectors/web_origin.json.gz`, recorded from `web_ui_security.py`.

use ai_intervention_agent::web::origin::{
    AllowedOrigin, VSCODE_WEBVIEW_PREFIX, allowed_write_origins, is_cross_origin_write,
    may_change_state, origin_parts,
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

fn externals(case: &Value) -> Vec<String> {
    case["externals"]
        .as_array()
        .expect("list")
        .iter()
        .map(|v| v.as_str().expect("text").to_owned())
        .collect()
}

fn allowed_for(case: &Value) -> Vec<AllowedOrigin> {
    let urls = externals(case);
    let refs: Vec<&str> = urls.iter().map(String::as_str).collect();
    allowed_write_origins(
        &text(case, "bind"),
        case["port"].as_u64().expect("port") as u16,
        &refs,
    )
}

#[test]
fn only_writes_and_the_feedback_read_change_state() {
    let data = vectors::load("web_origin").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "state") {
        let got = json!(may_change_state(&text(case, "method"), &text(case, "path")));
        replay.check("_may_change_state", case, &got, &case["out"]);
    }
    replay.finish("web_origin state");
}

#[test]
fn origins_are_cut_like_origin_parts_cuts_them() {
    let data = vectors::load("web_origin").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "origin_parts") {
        let got = match origin_parts(&text(case, "in")) {
            Some((scheme, host)) => json!([scheme, host]),
            None => Value::Null,
        };
        replay.check("_origin_parts", &case["in"], &got, &case["out"]);
    }
    replay.finish("web_origin origin_parts");
}

#[test]
fn cross_origin_writes_are_refused_like_the_baseline_refuses_them() {
    let data = vectors::load("web_origin").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "cross_origin") {
        let allowed = allowed_for(case);
        let got = json!(is_cross_origin_write(
            &text(case, "method"),
            case["origin"].as_str(),
            case["fetch_site"].as_str(),
            &text(case, "host"),
            &allowed,
            &text(case, "path"),
        ));
        replay.check("is_cross_origin_write", case, &got, &case["out"]);
    }
    replay.finish("web_origin cross_origin");
}

#[test]
fn the_allow_list_is_the_cors_list_plus_usable_external_urls() {
    let data = vectors::load("web_origin").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "allow_list") {
        let got: Vec<Value> = allowed_for(case)
            .into_iter()
            .map(|entry| match entry {
                AllowedOrigin::Exact(url) => json!(url),
                AllowedOrigin::Prefix(prefix) => {
                    assert_eq!(prefix, VSCODE_WEBVIEW_PREFIX);
                    json!({ "re": "^vscode-webview://" })
                }
            })
            .collect();
        replay.check("_allowed_write_origins", case, &json!(got), &case["out"]);
    }
    replay.finish("web_origin allow_list");
}
