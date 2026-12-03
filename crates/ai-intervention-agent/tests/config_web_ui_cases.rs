//! The route cases of `tests/test_web_ui_config.py`, one row for each Python test.
//!
//! The scenarios `config_web_ui_tasks`, `config_web_ui_submit_explicit`, `config_web_ui_static`
//! and `config_web_ui_notify` send the request of each case, with the body of the Python test, to
//! the Python oracle and to the Rust server. `contract.rs` compares the two answers on every
//! field. This test reads the answer that the oracle gave and makes the assertion that the
//! Python test makes. So a row names the test, the step that holds its request, and the claim.
//! A claim that fails here means that the scenario records something else than the test checks.
//!
//! A few rows use a scenario of another slice, where that scenario already sends the same request:
//! `misc_close_default` for `/api/close`, `misc_config_single_question` for the page config of a
//! single question, `static_locales_lottie` for the cache header of a Lottie file, and
//! `webcore_access_blocked_ips` for the refusal of a client that the access list does not admit.
//!
//! The Python cases that patch a module or a clock have no row here. `config_web_ui_failure.rs`
//! holds the `500` that a raising `get_task_queue` gives. `docs/rust-rewrite/api/gap-config.md`
//! names every other case of that kind and says what holds it or why it is n/a.

use aiia_contract::Layout;
use aiia_contract::transcript::{Body, Exchange, Transcript};
use serde_json::{Value, json};

/// One thing that a Python test asserts about an answer.
enum Claim {
    /// `assertEqual(status, n)` or `assertIn(status, [...])`.
    Status(&'static [u16]),
    /// `assertIn(text, response.content_type)` and the like.
    Header(&'static str, &'static str),
    /// The same inside `if resp.status_code == 200`, where the test checks nothing else.
    HeaderWhen200(&'static str, &'static str),
    /// `assertEqual(data[...], value)`, with a JSON pointer.
    Json(&'static str, Value),
    /// `assertIn(key, data)`.
    JsonKey(&'static str),
    /// `assertIsInstance(data, dict)`, with a JSON pointer.
    JsonObject(&'static str),
    /// `assertIn(text, html)`, with the case of the text.
    BodyHas(&'static str),
    /// `assertIn(b"html", response.data.lower())`.
    BodyHasLowered(&'static str),
    /// `assertNotIn(text, html)`.
    BodyLacks(&'static str),
}

struct Step {
    scenario: &'static str,
    id: &'static str,
    claims: Vec<Claim>,
}

struct Case {
    python: &'static str,
    steps: Vec<Step>,
}

fn step(scenario: &'static str, id: &'static str, claims: Vec<Claim>) -> Step {
    Step {
        scenario,
        id,
        claims,
    }
}

fn case(python: &'static str, steps: Vec<Step>) -> Case {
    Case { python, steps }
}

const TASKS: &str = "config_web_ui_tasks";
const EXPLICIT: &str = "config_web_ui_submit_explicit";
const STATIC: &str = "config_web_ui_static";
const NOTIFY: &str = "config_web_ui_notify";

fn cases() -> Vec<Case> {
    use Claim::{
        BodyHas, BodyHasLowered, BodyLacks, Header, HeaderWhen200, Json, JsonKey, JsonObject,
        Status,
    };
    let answered = json!({"user_input": "定向提交", "selected_options": [], "images": []});
    vec![
        case(
            "TestWebUIFinalPush::test_index_content_type",
            vec![step(
                STATIC,
                "index",
                vec![Status(&[200]), Header("content-type", "text/html")],
            )],
        ),
        case(
            "TestWebUIFinalPush::test_api_tasks_json",
            vec![step(
                TASKS,
                "final_push_list",
                vec![Status(&[200]), Header("content-type", "application/json")],
            )],
        ),
        case(
            "TestWebUIFinalPush::test_notification_config_update_sound",
            vec![step(NOTIFY, "update_sound", vec![Status(&[200])])],
        ),
        case(
            "TestWebUIFinalPush::test_notification_config_update_web",
            vec![step(NOTIFY, "update_web", vec![Status(&[200])])],
        ),
        case(
            "TestWebUITaskManagement::test_create_task_via_api",
            vec![step(TASKS, "task_mgmt_create", vec![Status(&[200, 400])])],
        ),
        case(
            "TestWebUITaskManagement::test_get_task_by_id",
            vec![step(TASKS, "task_mgmt_get", vec![Status(&[200, 404])])],
        ),
        case(
            "TestWebUITaskManagement::test_delete_task",
            vec![step(TASKS, "task_mgmt_delete", vec![Status(&[405])])],
        ),
        case(
            "TestWebUIStaticResources::test_favicon",
            vec![step(STATIC, "favicon", vec![Status(&[200, 204, 404, 302])])],
        ),
        case(
            "TestWebUIStaticResources::test_static_images",
            vec![step(STATIC, "static_image", vec![Status(&[200, 404])])],
        ),
        case(
            "TestWebUIStaticResources::test_robots_txt",
            vec![step(STATIC, "robots", vec![Status(&[200, 404])])],
        ),
        case(
            "TestWebUIErrorHandling::test_404_error",
            vec![step(STATIC, "not_found", vec![Status(&[404])])],
        ),
        case(
            "TestWebUIErrorHandling::test_invalid_json",
            vec![step(TASKS, "error_invalid_json", vec![Status(&[400, 500])])],
        ),
        case(
            "TestWebUIErrorHandling::test_missing_required_fields",
            vec![step(
                TASKS,
                "error_missing_fields",
                vec![Status(&[400, 500])],
            )],
        ),
        case(
            "TestWebUIMultipleTasks::test_create_multiple_tasks",
            [
                "multi_create_0",
                "multi_create_1",
                "multi_create_2",
                "multi_create_3",
                "multi_create_4",
            ]
            .into_iter()
            .map(|id| step(TASKS, id, vec![Status(&[200, 400])]))
            .collect(),
        ),
        case(
            "TestWebUIMultipleTasks::test_list_multiple_tasks",
            vec![step(
                TASKS,
                "multi_list",
                vec![Status(&[200]), JsonKey("/tasks")],
            )],
        ),
        case(
            "TestWebUIHealthAPI::test_health_check",
            vec![step(
                NOTIFY,
                "health",
                vec![Status(&[200]), JsonKey("/status")],
            )],
        ),
        case(
            "TestWebUIHealthAPI::test_health_check_content_type",
            vec![step(
                NOTIFY,
                "health",
                vec![Header("content-type", "application/json")],
            )],
        ),
        case(
            "TestWebUINotificationConfigAPI::test_get_notification_config",
            vec![step(
                NOTIFY,
                "read_before",
                vec![Status(&[200]), JsonObject("")],
            )],
        ),
        case(
            "TestWebUINotificationConfigAPI::test_get_notification_config_fields",
            vec![step(
                NOTIFY,
                "read_before",
                vec![Json("/status", json!("success")), JsonObject("/config")],
            )],
        ),
        case(
            "TestWebUIFeedbackPromptsAPI::test_get_feedback_prompts",
            vec![step(
                NOTIFY,
                "prompts",
                vec![Status(&[200]), JsonObject("")],
            )],
        ),
        case(
            "TestWebUIFeedbackAPI::test_get_feedback",
            vec![step(
                TASKS,
                "feedback_get",
                vec![
                    Status(&[200]),
                    Json("/status", json!("waiting")),
                    Json("/feedback", Value::Null),
                ],
            )],
        ),
        case(
            "TestWebUITaskActivateAPI::test_activate_nonexistent_task",
            vec![step(TASKS, "activate_missing", vec![Status(&[400])])],
        ),
        case(
            "TestWebUITaskActivateAPI::test_activate_task",
            vec![step(TASKS, "activate_it", vec![Status(&[200, 400, 404])])],
        ),
        case(
            "TestWebUITaskSubmitAPI::test_submit_nonexistent_task",
            vec![step(
                TASKS,
                "submit_missing_task",
                vec![Status(&[404, 400])],
            )],
        ),
        case(
            "TestWebUITaskSubmitAPI::test_task_submit_invalid_selected_options_returns_400",
            vec![
                step(TASKS, "submit_bad_options", vec![Status(&[400])]),
                step(
                    TASKS,
                    "submit_bad_options_task_after",
                    vec![Json("/task/status", json!("pending"))],
                ),
            ],
        ),
        case(
            "TestWebUITaskSubmitAPI::test_generic_submit_respects_explicit_task_id",
            vec![
                step(EXPLICIT, "submit_explicit", vec![Status(&[200])]),
                step(
                    EXPLICIT,
                    "active_after_explicit",
                    vec![Json("/task/status", json!("active"))],
                ),
                step(
                    EXPLICIT,
                    "pending_after_explicit",
                    vec![
                        Json("/task/status", json!("completed")),
                        Json("/task/result", answered),
                    ],
                ),
            ],
        ),
        case(
            "TestWebUITaskSubmitAPI::test_generic_submit_missing_explicit_task_id_returns_404",
            vec![
                step(EXPLICIT, "submit_missing", vec![Status(&[404])]),
                step(
                    EXPLICIT,
                    "active_after_missing",
                    vec![
                        Json("/task/status", json!("active")),
                        Json("/task/result", Value::Null),
                    ],
                ),
            ],
        ),
        case(
            "TestWebUIUpdateAPI::test_update_content",
            vec![step(
                TASKS,
                "update_content",
                vec![Status(&[200, 400, 404])],
            )],
        ),
        case(
            "TestWebUIStaticResourcesAPI::test_fonts_endpoint",
            vec![step(STATIC, "font", vec![Status(&[200, 404])])],
        ),
        case(
            "TestWebUIStaticResourcesAPI::test_icons_endpoint",
            vec![step(STATIC, "icon", vec![Status(&[200, 404])])],
        ),
        case(
            "TestWebUIStaticResourcesAPI::test_sounds_endpoint",
            vec![step(STATIC, "sound", vec![Status(&[200, 404])])],
        ),
        case(
            "TestWebUICloseAPI::test_close_endpoint",
            vec![step(
                "misc_close_default",
                "close",
                vec![Status(&[200, 400, 404, 500])],
            )],
        ),
        case(
            "TestWebUIAdvancedAPIs::test_api_submit_with_options",
            vec![step(
                TASKS,
                "advanced_submit_options",
                vec![Status(&[200, 400, 404])],
            )],
        ),
        case(
            "TestWebUIAdvancedAPIs::test_api_submit_with_images",
            vec![step(
                TASKS,
                "advanced_submit_images",
                vec![Status(&[200, 400, 404])],
            )],
        ),
        case(
            "TestWebUIAdvancedAPIs::test_api_config_get",
            vec![step(NOTIFY, "page_config", vec![Status(&[200, 404])])],
        ),
        case(
            "TestWebUIAdvancedAPIs::test_static_html",
            vec![step(
                STATIC,
                "index",
                vec![Status(&[200]), BodyHasLowered("html")],
            )],
        ),
        case(
            "TestWebUINotificationAPIs::test_update_all_notification_settings",
            vec![step(NOTIFY, "update_all", vec![Status(&[200])])],
        ),
        case(
            "TestWebUINotificationAPIs::test_update_bark_settings",
            vec![step(NOTIFY, "update_bark", vec![Status(&[200])])],
        ),
        case(
            "TestAPIRouteBranches::test_health_endpoint",
            vec![step(
                NOTIFY,
                "health",
                vec![Status(&[200]), Json("/status", json!("ok"))],
            )],
        ),
        case(
            // The Python test asks for `app.js?v=...`. That script is gone, so the claim reads the
            // same request on `code-highlight.js`, which the oracle answered in this golden.
            "TestStaticCacheHeaders::test_js_with_version_param",
            vec![step(
                "static_query_versions",
                "js-00",
                vec![HeaderWhen200("cache-control", "immutable")],
            )],
        ),
        case(
            "TestStaticCacheHeadersExtended::test_css_without_version",
            vec![step(
                STATIC,
                "style_without_version",
                vec![HeaderWhen200("cache-control", "86400")],
            )],
        ),
        case(
            "TestStaticCacheHeadersExtended::test_lottie_cache",
            vec![
                step(
                    STATIC,
                    "lottie",
                    vec![HeaderWhen200("cache-control", "2592000")],
                ),
                step(
                    "static_locales_lottie",
                    "hourglass-head-none",
                    vec![Status(&[200]), Header("cache-control", "2592000")],
                ),
            ],
        ),
        case(
            "TestIpDeniedAbort403::test_denied_ip_gets_403",
            vec![step(
                "webcore_access_blocked_ips",
                "via_not_allowed",
                vec![Status(&[403])],
            )],
        ),
        case(
            "TestIndexRenderTemplate::test_index_renders_html",
            vec![step(
                STATIC,
                "index",
                vec![
                    Status(&[200]),
                    BodyHas("AI Intervention Agent"),
                    BodyHas("main.css"),
                ],
            )],
        ),
        case(
            "TestIndexRenderTemplate::test_index_contains_csp_nonce",
            vec![step(
                STATIC,
                "index",
                vec![BodyLacks("{{ csp_nonce }}"), BodyHas("nonce=")],
            )],
        ),
        case(
            "TestIndexRenderTemplate::test_index_version_rendered",
            vec![step(STATIC, "index", vec![BodyLacks("{{ version }}")])],
        ),
        case(
            "TestSingleTaskPromptHtmlIsEmpty::test_the_server_sends_the_prompt_as_text_and_no_html",
            vec![step(
                "misc_config_single_question",
                "get",
                vec![
                    Status(&[200]),
                    Json("/prompt", json!("Pick **one** ✅")),
                    Json("/prompt_html", json!("")),
                ],
            )],
        ),
    ]
}

fn header<'a>(exchange: &'a Exchange, name: &str) -> Option<&'a str> {
    exchange
        .response
        .headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

fn json_body(exchange: &Exchange) -> Result<&Value, String> {
    match &exchange.response.body {
        Body::Json { value } => Ok(value),
        other => Err(format!("the body is not JSON: {other:?}")),
    }
}

fn text_body(exchange: &Exchange) -> Result<&str, String> {
    match &exchange.response.body {
        Body::Text { text } => Ok(text),
        other => Err(format!("the body is not text: {other:?}")),
    }
}

fn judge(exchange: &Exchange, claim: &Claim) -> Result<(), String> {
    let status = exchange.response.status;
    match claim {
        Claim::Status(allowed) => allowed
            .contains(&status)
            .then_some(())
            .ok_or_else(|| format!("status {status} is not in {allowed:?}")),
        Claim::Header(name, part) => match header(exchange, name) {
            Some(value) if value.contains(part) => Ok(()),
            other => Err(format!("header {name} is {other:?}, wanted {part:?} in it")),
        },
        Claim::HeaderWhen200(name, part) => {
            if status != 200 {
                return Ok(());
            }
            match header(exchange, name) {
                Some(value) if value.contains(part) => Ok(()),
                other => Err(format!("header {name} is {other:?}, wanted {part:?} in it")),
            }
        }
        Claim::Json(pointer, wanted) => {
            let found = json_body(exchange)?.pointer(pointer);
            if found == Some(wanted) {
                Ok(())
            } else {
                Err(format!("{pointer} is {found:?}, wanted {wanted}"))
            }
        }
        Claim::JsonKey(pointer) => json_body(exchange)?
            .pointer(pointer)
            .map(|_| ())
            .ok_or_else(|| format!("{pointer} is missing")),
        Claim::JsonObject(pointer) => {
            let found = json_body(exchange)?.pointer(pointer);
            if found.is_some_and(Value::is_object) {
                Ok(())
            } else {
                Err(format!("{pointer:?} is {found:?}, wanted an object"))
            }
        }
        Claim::BodyHas(part) => text_body(exchange)?
            .contains(part)
            .then_some(())
            .ok_or_else(|| format!("the page does not hold {part:?}")),
        Claim::BodyHasLowered(part) => text_body(exchange)?
            .to_lowercase()
            .contains(part)
            .then_some(())
            .ok_or_else(|| format!("the lowered page does not hold {part:?}")),
        Claim::BodyLacks(part) => {
            if text_body(exchange)?.contains(part) {
                Err(format!("the page holds {part:?}"))
            } else {
                Ok(())
            }
        }
    }
}

fn exchange<'a>(transcript: &'a Transcript, id: &str) -> Result<&'a Exchange, String> {
    transcript
        .exchanges
        .iter()
        .find(|exchange| exchange.step == id)
        .ok_or_else(|| format!("the golden of {} has no step {id}", transcript.scenario))
}

#[test]
fn the_recorded_answers_make_the_assertions_of_the_python_tests() {
    let layout = Layout::discover().expect("workspace layout");
    let table = cases();
    let mut failures = Vec::new();
    let mut checked = 0usize;
    for case in &table {
        for step in &case.steps {
            let transcript = match layout.load_golden(step.scenario) {
                Ok(transcript) => transcript,
                Err(error) => {
                    failures.push(format!(
                        "{}: golden {}: {error:#}",
                        case.python, step.scenario
                    ));
                    continue;
                }
            };
            let exchange = match exchange(&transcript, step.id) {
                Ok(exchange) => exchange,
                Err(message) => {
                    failures.push(format!("{}: {message}", case.python));
                    continue;
                }
            };
            for claim in &step.claims {
                checked += 1;
                if let Err(message) = judge(exchange, claim) {
                    failures.push(format!(
                        "{} at {}/{}: {message}",
                        case.python, step.scenario, step.id
                    ));
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {checked} claims fail:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert_eq!(
        table.len(),
        47,
        "38 cases of the route classes and 9 cases of other classes that read a route"
    );
}

#[test]
fn no_python_case_has_two_rows() {
    let mut seen = std::collections::BTreeSet::new();
    for case in cases() {
        assert!(seen.insert(case.python), "{} has two rows", case.python);
    }
}
