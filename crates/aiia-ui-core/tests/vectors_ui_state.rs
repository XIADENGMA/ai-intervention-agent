//! Replays what `tools/golden/js/ui_state.mjs` recorded from `state.js`: the tables of the three
//! state machines and about 360 machines that were driven step by step.
//!
//! A listener of the recording has a name and a spec. It records its call, and it may unsubscribe
//! or subscribe other listeners from inside the call. The `throw` flag of a spec has no Rust
//! counterpart, because a Rust listener cannot throw. The old script swallowed the exception and
//! went on with the next listener, which is what a listener that returns does.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use aiia_contract::vectors::{self, Replay};
use aiia_ui_core::state_machine::{
    Callback, Error, Kind, Machine, Unsubscribe, connection_status, content_status,
    interaction_phase,
};
use serde_json::{Map, Value, json};

#[derive(Clone)]
struct Spec {
    once: bool,
    unsubscribe: Vec<String>,
    subscribe: Vec<(String, String)>,
}

impl Spec {
    fn from_json(spec: &Value) -> Self {
        let words = |key: &str| -> Vec<String> {
            spec.get(key)
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .map(|item| item.as_str().expect("an id").to_owned())
                        .collect()
                })
                .unwrap_or_default()
        };
        Self {
            once: spec.get("once") == Some(&json!(true)),
            unsubscribe: words("unsubscribe"),
            subscribe: spec
                .get("subscribe")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .map(|item| {
                            (
                                item["id"].as_str().expect("an id").to_owned(),
                                item["fn"].as_str().expect("a function").to_owned(),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default(),
        }
    }
}

/// What the listeners of a scenario share.
#[derive(Clone)]
struct World {
    machine: Rc<Machine>,
    handles: Rc<RefCell<HashMap<String, Unsubscribe>>>,
    calls: Rc<RefCell<Vec<String>>>,
    fired: Rc<RefCell<HashSet<String>>>,
    functions: Rc<RefCell<HashMap<String, Callback>>>,
}

impl World {
    fn subscribe(&self, id: &str, function: &str) {
        let callback = self
            .functions
            .borrow()
            .get(function)
            .cloned()
            .unwrap_or_else(|| panic!("the recording names no function {function}"));
        let handle = self.machine.on_change(callback);
        self.handles.borrow_mut().insert(id.to_owned(), handle);
    }

    fn unsubscribe(&self, id: &str) {
        if let Some(handle) = self.handles.borrow().get(id) {
            handle.call();
        }
    }
}

fn describe(error: &Error) -> String {
    format!("{}: {error}", error.name())
}

fn outcome(result: Result<(), Error>) -> Value {
    json!(
        result
            .err()
            .map_or_else(|| "ok".to_owned(), |e| describe(&e))
    )
}

fn world(machine: Rc<Machine>, fns: &Map<String, Value>) -> World {
    let world = World {
        machine,
        handles: Rc::default(),
        calls: Rc::default(),
        fired: Rc::default(),
        functions: Rc::default(),
    };
    for (name, spec) in fns {
        let spec = Spec::from_json(spec);
        let shared = world.clone();
        let own = name.clone();
        let callback: Callback = Rc::new(move |previous, next| {
            shared
                .calls
                .borrow_mut()
                .push(format!("{own}:{previous}>{next}"));
            let first = !shared.fired.borrow().contains(&own);
            if !spec.once || first {
                shared.fired.borrow_mut().insert(own.clone());
                for id in &spec.unsubscribe {
                    shared.unsubscribe(id);
                }
                for (id, function) in &spec.subscribe {
                    shared.subscribe(id, function);
                }
            }
        });
        world.functions.borrow_mut().insert(name.clone(), callback);
    }
    world
}

fn step(world: &World, step: &Value) -> Value {
    let text = |key: &str| step[key].as_str().expect(key).to_owned();
    match step["op"].as_str().expect("an op") {
        "transition" => outcome(world.machine.transition(&text("target"))),
        "can" => json!(world.machine.can_transition(&text("target"))),
        "is" => json!(world.machine.is(&text("target"))),
        "reset" => outcome(world.machine.reset(&text("to"))),
        "subscribe" => {
            world.subscribe(&text("id"), &text("fn"));
            json!("ok")
        }
        "unsubscribe" => {
            world.unsubscribe(&text("id"));
            json!("ok")
        }
        "status" => json!("ok"),
        other => panic!("unknown step {other}"),
    }
}

#[test]
fn the_constants_and_the_tables_are_the_ones_of_the_script() {
    let vectors = vectors::load("ui_state").unwrap();
    let mut replay = Replay::new();
    let none = json!(null);
    replay.check(
        "connection status",
        &none,
        &json!({
            "IDLE": connection_status::IDLE,
            "CONNECTING": connection_status::CONNECTING,
            "CONNECTED": connection_status::CONNECTED,
            "DISCONNECTED": connection_status::DISCONNECTED,
            "RETRYING": connection_status::RETRYING,
            "CLOSED": connection_status::CLOSED,
        }),
        &vectors["connection_status"],
    );
    replay.check(
        "content status",
        &none,
        &json!({
            "SKELETON": content_status::SKELETON,
            "LOADING": content_status::LOADING,
            "READY": content_status::READY,
            "EMPTY": content_status::EMPTY,
            "ERROR": content_status::ERROR,
        }),
        &vectors["content_status"],
    );
    replay.check(
        "interaction phase",
        &none,
        &json!({
            "VIEWING": interaction_phase::VIEWING,
            "COMPOSING": interaction_phase::COMPOSING,
            "SUBMITTING": interaction_phase::SUBMITTING,
            "COOLDOWN": interaction_phase::COOLDOWN,
        }),
        &vectors["interaction_phase"],
    );
    let mut tables = Map::new();
    for kind in Kind::ALL {
        let mut table = Map::new();
        for (from, moves) in kind.transitions() {
            table.insert((*from).to_owned(), json!(moves));
        }
        tables.insert(kind.name().to_owned(), Value::Object(table));
    }
    replay.check(
        "transitions",
        &none,
        &Value::Object(tables),
        &vectors["transitions"],
    );
    replay.finish("ui_state tables");
}

#[test]
fn every_machine_does_what_the_script_did_after_every_step() {
    let vectors = vectors::load("ui_state").unwrap();
    let scenarios = vectors["scenarios"].as_array().unwrap();
    assert!(scenarios.len() >= 300, "the recording is not a stub");
    let mut replay = Replay::new();
    for (index, scenario) in scenarios.iter().enumerate() {
        let kind = scenario["kind"].as_str().unwrap();
        let initial = scenario["initial"].as_str().unwrap();
        let input = json!({"scenario": index, "kind": kind, "initial": initial});
        let made = Machine::create(kind, initial);
        let created = match &made {
            Ok(_) => "ok".to_owned(),
            Err(error) => describe(error),
        };
        replay.check("create", &input, &json!(created), &scenario["created"]);
        let Ok(machine) = made else {
            continue;
        };
        replay.check(
            "kind",
            &input,
            &json!(machine.kind().name()),
            &scenario["machine_kind"],
        );
        let world = world(machine, scenario["fns"].as_object().unwrap());
        let steps = scenario["steps"].as_array().unwrap();
        let want = scenario["snapshots"].as_array().unwrap();
        assert_eq!(steps.len(), want.len(), "scenario {index}");
        for (n, (one, want)) in steps.iter().zip(want).enumerate() {
            world.calls.borrow_mut().clear();
            let result = step(&world, one);
            let got = json!({
                "result": result,
                "status": world.machine.status(),
                "calls": world.calls.borrow().clone(),
            });
            let input = json!({"scenario": index, "step": n, "steps": &steps[..=n], "initial": initial, "kind": kind, "fns": scenario["fns"]});
            replay.check("step", &input, &got, want);
        }
    }
    replay.finish("ui_state scenarios");
}

#[test]
fn the_recording_reaches_the_errors_and_the_listener_quirks() {
    let vectors = vectors::load("ui_state").unwrap();
    let mut seen: HashMap<&str, bool> = HashMap::new();
    let mut mark = |name: &'static str, hit: bool| {
        *seen.entry(name).or_insert(false) |= hit;
    };
    for scenario in vectors["scenarios"].as_array().unwrap() {
        let created = scenario["created"].as_str().unwrap();
        mark(
            "an unknown machine",
            created.contains("unknown state machine"),
        );
        mark(
            "an invalid initial status",
            created.contains("initial state"),
        );
        let has_throw = scenario["fns"]
            .as_object()
            .unwrap()
            .values()
            .any(|spec| spec["throw"] == json!(true));
        for snapshot in scenario["snapshots"].as_array().unwrap() {
            let result = snapshot["result"].as_str().unwrap_or_default();
            mark("a refused move", result.starts_with("InvalidTransition"));
            mark("a refused reset", result.contains("reset target"));
            mark(
                "a listener that threw",
                has_throw && !snapshot["calls"].as_array().unwrap().is_empty(),
            );
            mark(
                "two calls in one move",
                snapshot["calls"].as_array().unwrap().len() >= 2,
            );
        }
    }
    let missing: Vec<&&str> = seen
        .iter()
        .filter(|(_, hit)| !**hit)
        .map(|(name, _)| name)
        .collect();
    assert!(
        missing.is_empty(),
        "the recording never reaches: {missing:?}"
    );
}
