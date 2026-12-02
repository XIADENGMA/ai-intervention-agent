//! Replays `contract/vectors/web_pages.json.gz`, recorded from the templates of the Python tree
//! and from Werkzeug's error pages.

use ai_intervention_agent::web::pages::{
    ErrorPage, SignInPage, html_escape, render_not_found, render_sign_in,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

fn cases<'a>(data: &'a Value, name: &str) -> &'a [Value] {
    data[name]
        .as_array()
        .unwrap_or_else(|| panic!("vector set {name} is missing"))
}

#[test]
fn the_not_found_page_matches_jinja() {
    let data = vectors::load("web_pages").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "not_found") {
        let got = render_not_found(
            case["path"].as_str().expect("path"),
            case["nonce"].as_str().expect("nonce"),
        );
        replay.check("render not_found.html", case, &json!(got), &case["out"]);
    }
    replay.finish("web_pages not_found");
}

#[test]
fn the_sign_in_page_matches_jinja() {
    let data = vectors::load("web_pages").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "sign_in") {
        let got = render_sign_in(&SignInPage {
            token_configured: case["configured"].as_bool().expect("configured"),
            can_make_token_here: case["can_make"].as_bool().expect("can_make"),
            port: u16::try_from(case["port"].as_u64().expect("port")).expect("port"),
            wait_seconds: case["wait"].as_u64().expect("wait"),
            csp_nonce: case["nonce"].as_str().expect("nonce"),
        });
        replay.check("render sign_in.html", case, &json!(got), &case["out"]);
    }
    replay.finish("web_pages sign_in");
}

#[test]
fn the_error_pages_are_the_pages_of_werkzeug() {
    let data = vectors::load("web_pages").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "errors") {
        let page = match case["page"].as_str().expect("page") {
            "BadRequest" => ErrorPage::BadRequest,
            "Forbidden" => ErrorPage::Forbidden,
            "NotFound" => ErrorPage::NotFound,
            "MethodNotAllowed" => ErrorPage::MethodNotAllowed,
            "PayloadTooLarge" => ErrorPage::PayloadTooLarge,
            "InternalServerError" => ErrorPage::InternalServerError,
            other => panic!("unknown page {other}"),
        };
        let got = page.body(case["description"].as_str());
        replay.check("get_body", case, &json!(got), &case["out"]);
    }
    replay.finish("web_pages errors");
}

#[test]
fn text_is_escaped_like_markupsafe() {
    let data = vectors::load("web_pages").expect("load vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "escape") {
        let got = html_escape(case["text"].as_str().expect("text"));
        replay.check("escape", case, &json!(got), &case["out"]);
    }
    replay.finish("web_pages escape");
}
