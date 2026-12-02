//! `contract/vectors/mdns_watch.json.gz`: the backoff and the watcher loop.
//!
//! A world is plain data: the network, the clocks, the answers of the refresh, and a script of
//! changes by tick. The recorder ran each one through the Python loop. Here the same world runs
//! through the Rust loop with a clock and a stop that the world moves by hand, so nothing waits.

use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard};

use ai_intervention_agent::clock::Clock;
use ai_intervention_agent::service::mdns::{
    Backoff, Failure, Look, MDNS_WATCH_INTERVAL_SECONDS, MdnsOutcome, MdnsPhase, NetworkSnapshot,
    RefreshReason, Stop, watch_network,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

use super::support::{
    Timeline, cases, optional_snapshot_from_json, optional_snapshot_to_json, snapshot_from_json,
    text,
};

/// What the Python world raises when the network cannot be read.
const SNAPSHOT_FAILURE: &str = "OSError: the interface list is not readable just now";

fn load() -> Value {
    vectors::load("mdns_watch").expect("load the mdns_watch vectors")
}

fn outcome(name: &str) -> MdnsOutcome {
    match name {
        "published" => MdnsOutcome::Published,
        "retry" => MdnsOutcome::Retry,
        "off" => MdnsOutcome::Off,
        other => panic!("unknown outcome {other}"),
    }
}

fn phase(name: &str) -> MdnsPhase {
    match name {
        "published" => MdnsPhase::Published,
        "failed" => MdnsPhase::Failed,
        "idle" => MdnsPhase::Idle,
        other => panic!("unknown phase {other}"),
    }
}

struct State {
    spec: Value,
    mono: f64,
    wall: f64,
    network: NetworkSnapshot,
    kind: MdnsPhase,
    basis: Option<NetworkSnapshot>,
    tick: u64,
    calls: Vec<Value>,
    snapshot_fails: bool,
}

/// The simulated computer. The loop sees it as its clock, its look, and through [`Ticks`] its
/// stop.
#[derive(Clone)]
struct World(Arc<Mutex<State>>);

impl World {
    fn new(spec: &Value) -> Self {
        Self(Arc::new(Mutex::new(State {
            spec: spec.clone(),
            mono: 5_000.0,
            wall: 1_800_000_000.0,
            network: snapshot_from_json(&spec["network"]),
            kind: phase(text(&spec["kind"], "kind")),
            basis: optional_snapshot_from_json(&spec["basis"]),
            tick: 0,
            calls: Vec::new(),
            snapshot_fails: false,
        })))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().expect("world lock")
    }

    /// One tick: the watcher waits. `true` once the ticks of the world are used up.
    fn advance(&self, interval: f64) -> bool {
        let mut state = self.state();
        state.tick += 1;
        if state.tick > state.spec["ticks"].as_u64().expect("ticks") {
            return true;
        }
        state.mono += interval;
        state.wall += interval;
        let tick = state.tick;
        let actions: Vec<Value> = state.spec["at"]
            .as_array()
            .expect("at")
            .iter()
            .filter(|entry| entry[0].as_u64() == Some(tick))
            .map(|entry| entry[1].clone())
            .collect();
        for action in &actions {
            act(&mut state, action);
        }
        false
    }

    fn result_for(state: &State, number: usize, reason: &str) -> MdnsOutcome {
        let spec = &state.spec;
        let scripted = spec["outcomes"].as_array().expect("outcomes");
        if number <= scripted.len() {
            return outcome(text(&scripted[number - 1], "outcome"));
        }
        for rule in spec["rules"].as_array().expect("rules") {
            if rule["reason"].as_str().is_some_and(|only| only != reason) {
                continue;
            }
            if !rule["network"].is_null() && snapshot_from_json(&rule["network"]) != state.network {
                continue;
            }
            return outcome(text(&rule["result"], "result"));
        }
        match text(&spec["then"], "then") {
            "auto" if state.network.publish_ip.is_some() => MdnsOutcome::Published,
            "auto" => MdnsOutcome::Retry,
            other => outcome(other),
        }
    }
}

fn act(state: &mut State, action: &Value) {
    if let Some(network) = action.get("network") {
        state.network = snapshot_from_json(network);
    } else if let Some(sleep) = action.get("sleep") {
        state.wall += sleep["wall"].as_f64().expect("wall");
        state.mono += sleep["mono"].as_f64().expect("mono");
    } else if let Some(fails) = action.get("snapshot_fails") {
        state.snapshot_fails = fails.as_bool().expect("flag");
    } else if let Some(pair) = action.get("phase") {
        state.kind = phase(text(&pair[0], "phase"));
        state.basis = optional_snapshot_from_json(&pair[1]);
    } else {
        panic!("unknown action {action}");
    }
}

impl Clock for World {
    fn unix_seconds(&self) -> f64 {
        self.state().wall
    }

    fn monotonic_seconds(&self) -> f64 {
        self.state().mono
    }
}

impl Look for World {
    async fn snapshot(&self) -> Result<NetworkSnapshot, Failure> {
        let state = self.state();
        if state.snapshot_fails {
            return Err(Failure(SNAPSHOT_FAILURE.to_owned()));
        }
        Ok(state.network.clone())
    }

    async fn phase(&self) -> (MdnsPhase, Option<NetworkSnapshot>) {
        let state = self.state();
        (state.kind, state.basis.clone())
    }

    async fn refresh(&self, reason: RefreshReason) -> Result<MdnsOutcome, Failure> {
        let mut state = self.state();
        let (tick, mono) = (state.tick, state.mono);
        state.calls.push(json!([tick, reason.as_str(), mono]));
        let takes = state.spec["refresh_takes"].as_f64().expect("takes");
        state.mono += takes;
        state.wall += takes;
        let number = state.calls.len();
        for raise in state.spec["raises"].as_array().expect("raises") {
            let hits = match &raise[0] {
                Value::String(all) => all == "all",
                number_value => number_value.as_u64() == u64::try_from(number).ok(),
            };
            if hits {
                return Err(Failure(format!(
                    "{}: {}",
                    text(&raise[1], "kind"),
                    text(&raise[2], "message")
                )));
            }
        }
        let result = Self::result_for(&state, number, reason.as_str());
        match result {
            MdnsOutcome::Published => {
                state.kind = MdnsPhase::Published;
                state.basis = Some(state.network.clone());
            }
            MdnsOutcome::Retry => {
                state.kind = MdnsPhase::Failed;
                state.basis = Some(state.network.clone());
            }
            MdnsOutcome::Off => {
                state.kind = MdnsPhase::Idle;
                state.basis = None;
            }
        }
        Ok(result)
    }
}

/// The stop of the loop: every wait is one tick of the world.
struct Ticks(World);

impl Stop for Ticks {
    fn wait(&mut self, interval: f64) -> impl Future<Output = bool> + Send {
        let stopped = self.0.advance(interval);
        async move { stopped }
    }
}

#[test]
fn the_backoff_grows_and_resets_like_python() {
    let data = load();
    let mut replay = Replay::new();
    for case in cases(&data, "backoff") {
        let mut backoff = Backoff::new();
        let mut steps = Vec::new();
        for op in case["ops"].as_array().expect("ops") {
            let result = match text(&op[0], "op") {
                "failed" => {
                    backoff.failed(op[1].as_f64().expect("now"), &snapshot_from_json(&op[2]));
                    Value::Null
                }
                "waiting" => json!(backoff.waiting(op[1].as_f64().expect("now"))),
                "reset" => {
                    backoff.reset();
                    Value::Null
                }
                other => panic!("unknown op {other}"),
            };
            steps.push(json!({
                "result": result,
                "retry_at": backoff.retry_at,
                "delay": backoff.delay,
                "failures": backoff.failures,
                "failed_on": optional_snapshot_to_json(backoff.failed_on.as_ref()),
            }));
        }
        replay.check("backoff", &case["ops"], &json!(steps), &case["steps"]);
    }
    replay.finish("mdns_watch backoff");
}

#[tokio::test(flavor = "current_thread")]
async fn the_loop_acts_like_python_in_every_world() {
    let data = load();
    let timeline = Timeline::new();
    let _capture = timeline.capture_logs();
    let mut replay = Replay::new();
    for case in cases(&data, "worlds") {
        let world = World::new(&case["spec"]);
        let mut ticks = Ticks(world.clone());
        watch_network(&world, &mut ticks, &world, MDNS_WATCH_INTERVAL_SECONDS).await;

        let state = world.state();
        let got = json!({
            "calls": state.calls,
            "logs": timeline
                .take()
                .iter()
                .map(|event| json!([event[1], event[2]]))
                .collect::<Vec<_>>(),
            "ended_at": state.tick,
            "phase": [state.kind.as_str(), optional_snapshot_to_json(state.basis.as_ref())],
        });
        let want = json!({
            "calls": case["calls"],
            "logs": case["logs"],
            "ended_at": case["ended_at"],
            "phase": case["phase"],
        });
        replay.check("world", &case["spec"]["name"], &got, &want);
    }
    replay.finish("mdns_watch worlds");
}
