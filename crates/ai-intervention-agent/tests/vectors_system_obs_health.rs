//! Replays `contract/vectors/system_obs_health.json.gz`: the status code and the exact text of the
//! answer of `GET /api/system/health` for scripted sources. The text carries the order of the keys
//! and the format of the numbers, so the replay renders the Rust body the way Flask does.

use ai_intervention_agent::process_meta::BuildInfo;
use ai_intervention_agent::web::json::flask_json;
use ai_intervention_agent::web::system_health::{
    HealthInputs, HostDetails, RecentErrorsCheck, SseBusCheck, TaskQueueCheck, health_report,
    notification_summary,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

fn count(value: &Value) -> u64 {
    value.as_u64().expect("a count")
}

/// A check is either its figures or the text of the failure that the fake raised.
fn check<T>(case: &Value, figures: impl FnOnce(&Value) -> T) -> Result<T, String> {
    match case.get("error") {
        Some(message) => Err(message.as_str().expect("text").to_owned()),
        None => Ok(figures(case)),
    }
}

fn inputs(case: &Value) -> HealthInputs {
    let now = case["now"].as_f64().expect("now");
    let host = &case["host"];
    HealthInputs {
        now,
        sse_bus: check(&case["sse"], |sse| SseBusCheck {
            subscriber_count: count(&sse["snapshot"]["subscriber_count"]),
            backpressure_discards: count(&sse["snapshot"]["backpressure_discards"]),
            gap_warnings_emitted: count(&sse["snapshot"]["gap_warnings_emitted"]),
        }),
        task_queue: check(&case["task_queue"], |queue| TaskQueueCheck {
            total: count(&queue["figures"]["total"]),
            max_tasks: count(&queue["figures"]["max_tasks"]),
        }),
        recent_errors: check(&case["recent_errors"], |errors| RecentErrorsCheck {
            count_last_5min: count(&errors["count"]),
            buffer_total: count(&errors["total"]),
        }),
        notification: notification_summary(&case["notification"], now),
        host: HostDetails {
            version: host["version"].as_str().map(str::to_owned),
            uptime_seconds: host["uptime"].as_f64(),
            config_file_path: host["config_file_path"].as_str().map(str::to_owned),
            web_ui_env_overrides: host["env_overrides"].as_object().cloned(),
            build: host["build"].as_object().map(|build| BuildInfo {
                git_commit: build["git_commit"].as_str().expect("text").to_owned(),
                git_branch: build["git_branch"].as_str().expect("text").to_owned(),
                git_dirty: build["git_dirty"].as_str().expect("text").to_owned(),
            }),
        },
        authorized: case["authorized"].as_bool().expect("flag"),
    }
}

#[test]
fn the_health_answer_matches_python_status_and_text() {
    let data = vectors::load("system_obs_health").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["cases"].as_array().expect("cases") {
        let (status, body) = health_report(&inputs(case));
        let got = json!([status.as_u16(), flask_json(&body)]);
        let want = json!([case["status_code"], case["out"]]);
        replay.check("health", case, &got, &want);
    }
    replay.finish("system_obs_health");
}
