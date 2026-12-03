//! The main page for each setting that changes it, replayed from the goldens.
//!
//! The contract suite runs the scenarios that put a page setting into the config file against the
//! real server. These tests give the same setting to the page as a `Config` value and replay the
//! same scenario steps in process, so a page that ignores a setting fails in a second and without
//! a server. The answers must match the golden file. The goldens of the pages were recorded from
//! the Rust server when the page became the WebAssembly page, and the rest from the Python oracle.

use std::collections::BTreeMap;

use ai_intervention_agent::config::Config;
use ai_intervention_agent::web::state::WebSettings;
use ai_intervention_agent::web::{self, AppState};
use aiia_contract::exec::{classify, decode_body};
use aiia_contract::scenario::{Decode, RequestStep, Scenario, Step};
use aiia_contract::transcript::{Body, Context, Exchange, Response, SentRequest, Transcript};
use aiia_contract::{Layout, compare};
use axum::Router;
use axum::body::{Body as HttpBody, to_bytes};
use axum::http::Request;
use serde_json::Value;
use tower::ServiceExt;

mod page_build;

/// The scenarios that put a page setting into the config file.
const CONFIG_SCENARIOS: [&str; 6] = [
    "pages_index_language_en",
    "pages_index_language_zh_cn",
    "pages_index_language_zh_tw",
    "pages_index_language_unlisted",
    "pages_index_ios_dismissed",
    "pages_index_zh_cn_ios_dismissed",
];

const PORT: u16 = 18765;

fn load(layout: &Layout, name: &str) -> Scenario {
    layout
        .load_scenarios(&[name.to_owned()])
        .expect("scenario files")
        .into_iter()
        .find(|scenario| scenario.name == name)
        .unwrap_or_else(|| panic!("no scenario {name}"))
}

/// The settings of a scenario, as the typed `Config`. The overlay uses the shape of the file.
fn config_of(scenario: &Scenario) -> Config {
    serde_json::from_value(Value::Object(scenario.config.clone())).expect("a config overlay")
}

fn app(config: Config) -> Router {
    // The page needs a build of the WebAssembly page. The goldens hide the version in its URL.
    let settings = WebSettings {
        wasm_ui: page_build::ui(),
        ..WebSettings::default()
    };
    web::app(AppState::for_tests_with_settings(
        "127.0.0.1",
        PORT,
        config,
        settings,
    ))
}

/// The text of a step, with the `{{port}}` style placeholders of the harness filled in.
fn fill(text: &str) -> String {
    text.replace("{{port}}", &PORT.to_string())
        .replace("{{host}}", "127.0.0.1")
        .replace("{{base_url}}", &format!("http://127.0.0.1:{PORT}"))
}

/// What the harness stores for a response: the body is decoded when the step asks, and text is
/// kept as text.
fn stored(
    status: u16,
    headers: Vec<(String, String)>,
    bytes: Vec<u8>,
    decode: Option<Decode>,
) -> Response {
    let (bytes, decoded) = match decode {
        Some(wanted) => decode_body(wanted, &headers, bytes).expect("the body decodes"),
        None => (bytes, false),
    };
    let plain: Vec<(String, String)> = if decoded {
        headers
            .iter()
            .filter(|(name, _)| !name.eq_ignore_ascii_case("content-encoding"))
            .cloned()
            .collect()
    } else {
        headers.clone()
    };
    Response {
        status,
        body: classify(&plain, &bytes),
        headers,
    }
}

async fn request(app: &Router, step: &RequestStep, label: String) -> Exchange {
    assert!(
        step.json.is_none()
            && step.form.is_none()
            && step.multipart.is_none()
            && step.text.is_none()
            && step.base64.is_none(),
        "{label}: the replay sends no body"
    );
    let method = step.method.to_ascii_uppercase();
    let path = fill(&step.path);
    let shown: BTreeMap<String, String> = step
        .headers
        .iter()
        .map(|(name, value)| (name.clone(), fill(value)))
        .collect();
    let mut builder = Request::builder()
        .method(method.as_str())
        .uri(path.as_str());
    // The harness client adds these three. A step can override them.
    let defaults = [
        ("host", format!("127.0.0.1:{PORT}")),
        ("accept", "*/*".to_owned()),
        ("user-agent", "aiia-contract/1".to_owned()),
    ];
    for (name, value) in &defaults {
        if !shown.keys().any(|given| given.eq_ignore_ascii_case(name)) {
            builder = builder.header(*name, value);
        }
    }
    for (name, value) in &shown {
        builder = builder.header(name, value);
    }
    let response = app
        .clone()
        .oneshot(builder.body(HttpBody::empty()).expect("request"))
        .await
        .expect("response");
    let (parts, body) = response.into_parts();
    let headers = parts
        .headers
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_owned(),
                String::from_utf8_lossy(value.as_bytes()).into_owned(),
            )
        })
        .collect();
    let bytes = to_bytes(body, usize::MAX).await.expect("body").to_vec();
    Exchange {
        step: label,
        request: SentRequest {
            method,
            path,
            headers: shown,
            body: None,
        },
        response: stored(parts.status.as_u16(), headers, bytes, step.decode),
    }
}

/// Run the steps of a scenario against the router, as the harness runs them against a server.
async fn replay(scenario: &Scenario, config: Config) -> Transcript {
    let app = app(config);
    let mut exchanges = Vec::new();
    for step in &scenario.steps {
        match step {
            Step::Request(step) => {
                let times = step.repeat.unwrap_or(1);
                for n in 0..times {
                    let label = if step.repeat.is_some() {
                        format!("{}#{n}", step.id)
                    } else {
                        step.id.clone()
                    };
                    exchanges.push(request(&app, step, label).await);
                }
            }
            Step::Sleep { ms } => tokio::time::sleep(std::time::Duration::from_millis(*ms)).await,
            _ => panic!("{}: the replay runs plain requests only", scenario.name),
        }
    }
    Transcript {
        scenario: scenario.name.clone(),
        recorded_with: "in-process replay".to_owned(),
        context: Context {
            base_url: format!("http://127.0.0.1:{PORT}"),
            port: PORT,
            state_dir: String::new(),
            vars: BTreeMap::new(),
        },
        exchanges,
        aborted: None,
    }
}

fn page_text(golden: &Transcript) -> &str {
    let exchange = golden
        .exchanges
        .iter()
        .find(|exchange| exchange.step == "page")
        .expect("a page step");
    match &exchange.response.body {
        Body::Text { text } => text,
        other => panic!("the page is not text: {other:?}"),
    }
}

#[tokio::test]
async fn each_setting_gives_the_page_the_oracle_gave() {
    let layout = Layout::discover().expect("workspace root");
    for name in CONFIG_SCENARIOS {
        let scenario = load(&layout, name);
        let golden = layout.load_golden(name).expect("golden file");
        let run = replay(&scenario, config_of(&scenario)).await;
        let mismatches = compare(&golden, &run, &scenario);
        assert!(
            mismatches.is_empty(),
            "{name} differs from the oracle:\n{}",
            mismatches
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("\n")
        );
    }
}

/// A replay that never read the setting would pass against goldens that all hold the default
/// page. These goldens differ where the setting matters, and the markers below say where.
#[test]
fn the_goldens_show_what_each_setting_changes() {
    let layout = Layout::discover().expect("workspace root");
    let page = |name: &str| {
        let golden = layout.load_golden(name).expect("golden file");
        page_text(&golden).to_owned()
    };
    let default = page("pages_index_default");
    let english = page("pages_index_language_en");
    let chinese = page("pages_index_language_zh_cn");
    let traditional = page("pages_index_language_zh_tw");
    let unlisted = page("pages_index_language_unlisted");
    let dismissed = page("pages_index_ios_dismissed");
    let both = page("pages_index_zh_cn_ios_dismissed");

    // `auto` leaves the choice to the client and inlines no catalog.
    assert!(default.starts_with("<!doctype html>\n<html lang=\"en\" dir=\"ltr\">"));
    assert!(default.contains("window.AIIA_CONFIG_LANG = \"auto\";"));
    assert!(!default.contains("window._AIIA_INLINE_LOCALE_LANG = "));
    assert!(!default.contains("window._AIIA_INLINE_LOCALE = "));
    assert!(default.contains("window.AIIA_IOS_A2HS_DISMISSED = false;"));
    // A language the server has a catalog for is inlined and sets the `lang` of the page.
    for (html, tag) in [
        (&english, "en"),
        (&chinese, "zh-CN"),
        (&traditional, "zh-TW"),
    ] {
        let head = format!("<!doctype html>\n<html lang=\"{tag}\" dir=\"ltr\">");
        assert!(html.starts_with(&head), "{tag}");
        let inline = format!("window._AIIA_INLINE_LOCALE_LANG = \"{tag}\";");
        assert!(html.contains(&inline), "{tag}");
        assert!(html.contains("window._AIIA_INLINE_LOCALE = {"), "{tag}");
        let configured = format!("window.AIIA_CONFIG_LANG = \"{tag}\";");
        assert!(html.contains(&configured), "{tag}");
    }
    assert_ne!(english, chinese);
    assert_ne!(chinese, traditional);
    // Any other value reaches the client as it is, with no catalog.
    assert!(unlisted.contains("window.AIIA_CONFIG_LANG = \"fr\";"));
    assert!(!unlisted.contains("window._AIIA_INLINE_LOCALE_LANG = "));
    assert!(!unlisted.contains("window._AIIA_INLINE_LOCALE = "));
    assert!(unlisted.starts_with("<!doctype html>\n<html lang=\"en\" dir=\"ltr\">"));
    // The hint flag is one line of the page.
    assert!(dismissed.contains("window.AIIA_IOS_A2HS_DISMISSED = true;"));
    assert!(both.contains("window.AIIA_IOS_A2HS_DISMISSED = true;"));
    assert!(chinese.contains("window.AIIA_IOS_A2HS_DISMISSED = false;"));
}
