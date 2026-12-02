//! Replays `contract/vectors/mcp_settings.json.gz`: the feedback and Web UI settings, the wait
//! of the backend and the readable start of a task id.

use ai_intervention_agent::config::model::{Config, FeedbackConfig};
use ai_intervention_agent::mcp::settings::{
    FeedbackSettings, WebUiSettings, calculate_backend_timeout,
};
use ai_intervention_agent::mcp::taskid::prefix_for;
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

fn presets_json(settings: &FeedbackSettings) -> Value {
    Value::Array(
        settings
            .prompt_suffix_presets
            .iter()
            .map(|preset| {
                json!({"phase": preset.phase, "label": preset.label, "suffix": preset.suffix})
            })
            .collect(),
    )
}

#[test]
fn feedback_settings_match_python() {
    let data = vectors::load("mcp_settings").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["feedback"].as_array().expect("cases") {
        let feedback: FeedbackConfig =
            serde_json::from_value(case["feedback"].clone()).expect("typed feedback");
        let settings = FeedbackSettings::from_config(&feedback);
        let got = json!({
            "timeout": settings.timeout,
            "auto_resubmit_timeout": settings.auto_resubmit_timeout,
            "resubmit_prompt": settings.resubmit_prompt,
            "prompt_suffix": settings.prompt_suffix,
            "resubmit_followups": settings.resubmit_followups,
            "resubmit_mode": settings.resubmit_mode,
            "prompt_suffix_presets": presets_json(&settings),
        });
        replay.check("feedback", &case["feedback"], &got, &case["out"]);
    }
    replay.finish("mcp_settings feedback");
}

#[test]
fn long_texts_are_cut_like_python() {
    let data = vectors::load("mcp_settings").expect("load vectors");
    let mut replay = Replay::new();
    for probe in data["limits"].as_array().expect("probes") {
        let field = probe["field"].as_str().expect("field");
        let unit = probe["unit"].as_str().expect("unit");
        let count = probe["count"].as_u64().expect("count") as usize;
        let text = unit.repeat(count);
        let mut feedback = FeedbackConfig {
            resubmit_prompt: "again".into(),
            prompt_suffix: String::new(),
            ..FeedbackConfig::default()
        };
        match field {
            "resubmit_prompt" => feedback.resubmit_prompt = text,
            "prompt_suffix" => feedback.prompt_suffix = text,
            "followup" => feedback.resubmit_followups = vec![text],
            _ => {
                let mut preset = serde_json::Map::new();
                preset.insert("phase".into(), json!("p"));
                preset.insert("suffix".into(), json!(text));
                feedback.prompt_suffix_presets = vec![preset];
            }
        }
        let settings = FeedbackSettings::from_config(&feedback);
        let kept: Option<String> = match field {
            "resubmit_prompt" => Some(settings.resubmit_prompt),
            "prompt_suffix" => Some(settings.prompt_suffix),
            "followup" => settings.resubmit_followups.first().cloned(),
            _ => settings
                .prompt_suffix_presets
                .first()
                .map(|preset| preset.suffix.clone()),
        };
        let got = match kept {
            Some(text) => {
                let chars: Vec<char> = text.chars().collect();
                let head: String = chars.iter().take(2).collect();
                let tail: String = chars[chars.len().saturating_sub(2)..].iter().collect();
                json!({"length": chars.len(), "head": head, "tail": tail})
            }
            None => json!({}),
        };
        let want = match probe.get("length") {
            Some(_) => {
                json!({"length": probe["length"], "head": probe["head"], "tail": probe["tail"]})
            }
            None => json!({}),
        };
        replay.check("limit", &json!([field, unit, count]), &got, &want);
    }
    replay.finish("mcp_settings limits");
}

#[test]
fn backend_timeout_matches_python() {
    let data = vectors::load("mcp_settings").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["timeouts"].as_array().expect("cases") {
        let input = case["in"].as_array().expect("input");
        let got = calculate_backend_timeout(
            input[0].as_i64().expect("auto"),
            input[1].as_i64().expect("ceiling"),
            input[2].as_bool().expect("infinite"),
            input[3].as_i64().expect("configured"),
        );
        replay.check("timeout", &case["in"], &json!(got), &case["out"]);
    }
    replay.finish("mcp_settings timeouts");
}

#[test]
fn web_ui_settings_match_python() {
    let data = vectors::load("mcp_settings").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["web_ui"].as_array().expect("cases") {
        let config: Config = serde_json::from_value(case["sections"].clone()).expect("typed");
        let env = case["env"].as_object().expect("env");
        let lookup = |name: &str| env.get(name).and_then(Value::as_str).map(str::to_owned);
        let got = match WebUiSettings::from_config(&config, &lookup) {
            Ok((settings, auto)) => json!({"ok": {
                "host": settings.host,
                "port": settings.port,
                "language": settings.language,
                "timeout": settings.timeout,
                "max_retries": settings.max_retries,
                "retry_delay": settings.retry_delay,
                "external_base_url": settings.external_base_url,
                "mdns_hostname": settings.mdns_hostname,
                "trusted_hosts": settings.trusted_hosts,
                "replace_older_web_ui": settings.replace_older_web_ui,
                "auto_resubmit_timeout": auto,
            }}),
            Err(err) => json!({"error": err.to_string()}),
        };
        replay.check(
            "web_ui",
            &json!([case["sections"], case["env"]]),
            &got,
            &case["out"],
        );
    }
    replay.finish("mcp_settings web_ui");
}

#[test]
fn task_id_prefix_matches_python() {
    let data = vectors::load("mcp_settings").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["prefixes"].as_array().expect("cases") {
        let name = case["name"].as_str().expect("name");
        replay.check(
            "prefix",
            &json!(name),
            &json!(prefix_for(name)),
            &case["out"],
        );
    }
    replay.finish("mcp_settings prefixes");
}
