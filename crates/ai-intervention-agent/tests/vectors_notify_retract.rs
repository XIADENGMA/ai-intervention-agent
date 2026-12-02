//! Replays `contract/vectors/notify_retract.json.gz`, recorded from `bark_retract.py`.
//!
//! Each case is a script of ledger operations with the answers that Python gave. The ledger
//! runs under a clock that only the script moves.

use std::sync::Arc;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::notify::retract::{self, Limits, RetractionLedger, Target, push_id};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

fn targets(data: &Value) -> Vec<Target> {
    data["targets"]
        .as_array()
        .expect("targets")
        .iter()
        .map(|pair| {
            Target::new(
                pair[0].as_str().expect("url"),
                pair[1].as_str().expect("device key"),
            )
        })
        .collect()
}

fn dump(list: &[Target]) -> Value {
    Value::Array(
        list.iter()
            .map(|target| json!([target.url, target.device_key]))
            .collect(),
    )
}

fn limits_of(case: &Value) -> Limits {
    let limits = &case["limits"];
    if limits.is_null() {
        return Limits::default();
    }
    Limits {
        sent_max: limits["sent_max"].as_u64().expect("sent_max") as usize,
        ended_max: limits["ended_max"].as_u64().expect("ended_max") as usize,
        ended_ttl_s: limits["ended_ttl_s"].as_f64().expect("ended_ttl_s"),
    }
}

#[test]
fn ledger_scripts_match_python() {
    let data = vectors::load("notify_retract").expect("load vectors");
    let known = targets(&data);
    let target_at = |op: &Value| known[op[2].as_u64().expect("target index") as usize].clone();
    let mut replay = Replay::new();
    for (number, case) in data["cases"].as_array().expect("cases").iter().enumerate() {
        let clock = Arc::new(ManualClock::new(0.0));
        let ledger = RetractionLedger::with_limits(clock.clone(), limits_of(case));
        let script = case["script"].as_array().expect("script");
        let want = case["out"].as_array().expect("out");
        for (step, op) in script.iter().enumerate() {
            let task = op[1].as_str().unwrap_or_default();
            let got = match op[0].as_str().expect("operation") {
                "begin" => json!(ledger.begin(task, &target_at(op))),
                "finish" => {
                    dump(&ledger.finish(task, &target_at(op), op[3].as_bool().expect("reached")))
                }
                "retract" => dump(&ledger.retract(task)),
                "advance" => {
                    clock.advance(op[1].as_f64().expect("seconds"));
                    Value::Null
                }
                other => panic!("unknown operation {other}"),
            };
            let place = format!("script {number} step {step}");
            replay.check(&place, &json!([case["limits"], op]), &got, &want[step]);
        }
    }
    replay.finish("notify_retract");
}

#[test]
fn push_ids_match_python() {
    let data = vectors::load("notify_retract").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["push_ids"].as_array().expect("push ids") {
        let got = json!(push_id(case["in"].as_str().expect("task id")));
        replay.check("push_id", &case["in"], &got, &case["out"]);
    }
    replay.finish("notify_retract push ids");
}

#[test]
fn constants_match_python() {
    let data = vectors::load("notify_retract").expect("load vectors");
    let constants = &data["constants"];
    assert_eq!(constants["PUSH_ID_PREFIX"], json!(retract::PUSH_ID_PREFIX));
    assert_eq!(constants["PUSH_ID_DIGITS"], json!(retract::PUSH_ID_DIGITS));
    assert_eq!(constants["SENT_MAX"], json!(retract::SENT_MAX));
    assert_eq!(constants["ENDED_MAX"], json!(retract::ENDED_MAX));
    assert_eq!(constants["ENDED_TTL_S"], json!(retract::ENDED_TTL_S));
}
