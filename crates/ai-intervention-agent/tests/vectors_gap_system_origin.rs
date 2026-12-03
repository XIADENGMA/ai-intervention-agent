//! Replays `contract/vectors/gap_system_origin.json.gz`, recorded from `web_ui_security.py`.
//!
//! It locks the policy table of `tests/test_cross_origin_writes_r787.py`: `TestThePolicy` and
//! `TestTheOneGetThatClearsState`, with the allow-list and the `Host` of that file, and the
//! allow-list that a Web UI builds for the ports and URLs the file uses. The `web_origin` vector
//! samples the same rule at random. This one holds every call of the file.

use ai_intervention_agent::web::origin::{
    AllowedOrigin, VSCODE_WEBVIEW_PREFIX, allowed_write_origins, is_cross_origin_write,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

/// The allow-list that the vector names. `test` is the list of the Python file: two exact origins
/// and the pattern of the VS Code webview. `none` is empty.
fn list(data: &Value, name: &str) -> Vec<AllowedOrigin> {
    data["lists"][name]
        .as_array()
        .unwrap_or_else(|| panic!("allow-list {name} is missing"))
        .iter()
        .map(|entry| {
            let text = entry.as_str().expect("text");
            if text.starts_with('^') {
                assert_eq!(text, format!("^{VSCODE_WEBVIEW_PREFIX}"));
                AllowedOrigin::Prefix(VSCODE_WEBVIEW_PREFIX)
            } else {
                AllowedOrigin::Exact(text.to_owned())
            }
        })
        .collect()
}

#[test]
fn every_call_of_the_python_policy_tests_is_refused_or_allowed_as_python_does() {
    let data = vectors::load("gap_system_origin").expect("load vectors");
    let (test, none) = (list(&data, "test"), list(&data, "none"));
    let mut replay = Replay::new();
    for case in data["literal"].as_array().expect("literal calls") {
        let allowed = match case["allow"].as_str().expect("list name") {
            "test" => &test,
            _ => &none,
        };
        let got = json!(is_cross_origin_write(
            case["method"].as_str().expect("method"),
            case["origin"].as_str(),
            case["fetch_site"].as_str(),
            case["host"].as_str().expect("host"),
            allowed,
            case["path"].as_str().expect("path"),
        ));
        replay.check("literal call", case, &got, &case["refused"]);
    }
    replay.finish("gap_system_origin literal");
}

#[test]
fn every_combination_of_the_values_the_python_file_uses_is_judged_as_python_judges_it() {
    let data = vectors::load("gap_system_origin").expect("load vectors");
    let (test, none) = (list(&data, "test"), list(&data, "none"));
    let mut replay = Replay::new();
    for row in data["grid"].as_array().expect("grid") {
        // [method, path, origin, fetch_site, host, allow, refused]
        let allowed = match row[5].as_str().expect("list name") {
            "test" => &test,
            _ => &none,
        };
        let got = json!(is_cross_origin_write(
            row[0].as_str().expect("method"),
            row[2].as_str(),
            row[3].as_str(),
            row[4].as_str().expect("host"),
            allowed,
            row[1].as_str().expect("path"),
        ));
        replay.check("grid case", row, &got, &row[6]);
    }
    replay.finish("gap_system_origin grid");
}

#[test]
fn the_allow_list_of_a_web_ui_holds_its_own_port_the_webview_and_the_urls_it_was_given() {
    let data = vectors::load("gap_system_origin").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["allow_list"].as_array().expect("allow-lists") {
        let urls: Vec<&str> = case["externals"]
            .as_array()
            .expect("urls")
            .iter()
            .map(|url| url.as_str().expect("text"))
            .collect();
        let allowed = allowed_write_origins(
            case["bind"].as_str().expect("bind"),
            u16::try_from(case["port"].as_u64().expect("port")).expect("a port"),
            &urls,
        );
        let got: Vec<Value> = allowed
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
    replay.finish("gap_system_origin allow_list");
}
