//! Replays what `tools/golden/js/ui_tri_state.mjs` recorded from the old page: the controller of the
//! tri-state panel, driven step by step over a fake root, and the bootstrap, run over a fake
//! document with many addresses.
//!
//! The fake root of the recording and `FakePanel` write the same trace lines, in the order that the
//! writes happen, so a difference in order shows as a difference in the trace.

use std::rc::Rc;

use aiia_contract::vectors::{Replay, load};
use aiia_ui::tri_state::doubles::FakePanel;
use aiia_ui::tri_state::{ClickHandler, Controller, Data, Options, PanelDom, mount};
use aiia_ui_core::state_machine::{Kind, Machine, content_status};
use aiia_ui_core::tri_state::{
    DEFAULT_EMPTY_MODE, DEFAULT_ERROR_MODE, DEFAULT_STATE, DebugOverrides, EMPTY_MODES,
    ERROR_MODES, STATES, VERSION,
};
use serde_json::{Value, json};

fn root(initial: &Value) -> FakePanel {
    let mut data = Vec::new();
    for (key, name) in [
        (Data::State, "state"),
        (Data::ErrorMode, "errorMode"),
        (Data::EmptyMode, "emptyMode"),
    ] {
        if let Some(value) = initial.get(name).and_then(Value::as_str) {
            data.push((key, value));
        }
    }
    FakePanel::new(&data)
}

/// An option that the old script reads with `typeof x === 'string'`.
fn text(options: &Value, key: &str) -> Option<String> {
    options.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn describe(error: &aiia_ui_core::state_machine::Error) -> String {
    format!("{}: {error}", error.name())
}

fn outcome(result: Result<(), aiia_ui_core::state_machine::Error>) -> Value {
    json!(
        result
            .err()
            .map_or_else(|| "ok".to_owned(), |e| describe(&e))
    )
}

fn snapshot(result: Value, panel: &FakePanel) -> Value {
    json!({"result": result, "trace": panel.take_trace(), "root": panel.view()})
}

fn play_controller(spec: &Value) -> Vec<Value> {
    let panel = root(&spec["root"]);
    let machine = spec["machine"]
        .as_str()
        .map(|initial| Machine::create("content", initial).expect("a content status"));
    let on_action: Option<ClickHandler> = (spec["on_action"] == json!(true)).then(|| {
        let sink = panel.clone();
        let handler: ClickHandler =
            Rc::new(move |action, _meta| sink.note(format!("action {action}")));
        handler
    });
    let options = &spec["options"];
    let dom: Rc<dyn PanelDom> = Rc::new(panel.clone());
    let mut controller = Some(Controller::new(
        dom,
        Options {
            initial_state: text(options, "initialState"),
            initial_error_mode: text(options, "initialErrorMode"),
            initial_empty_mode: text(options, "initialEmptyMode"),
            state_machine: machine.clone(),
            on_action,
        },
    ));
    let mut snapshots = vec![snapshot(json!("created"), &panel)];
    for step in spec["steps"].as_array().expect("steps") {
        let value = || step["value"].as_str().expect("a value");
        // The recording uses the setters and the getters before `dispose` only.
        let live = || {
            controller
                .as_ref()
                .expect("a controller that is not disposed")
        };
        let result = match step["op"].as_str().expect("an op") {
            "set_state" => json!(live().set_state(value())),
            "set_error_mode" => json!(live().set_error_mode(value())),
            "set_empty_mode" => json!(live().set_empty_mode(value())),
            "get_state" => json!(live().state()),
            "get_error_mode" => json!(live().error_mode()),
            "get_empty_mode" => json!(live().empty_mode()),
            "transition" => {
                let target = step["target"].as_str().expect("a target");
                outcome(machine.as_ref().expect("a machine").transition(target))
            }
            "reset" => {
                let to = step["to"].as_str().expect("a target");
                outcome(machine.as_ref().expect("a machine").reset(to))
            }
            "click" => {
                panel.fire_click(step["action"].as_str());
                json!("ok")
            }
            "dispose" => {
                drop(controller.take());
                json!("ok")
            }
            other => panic!("unknown step {other}"),
        };
        snapshots.push(snapshot(result, &panel));
    }
    snapshots
}

fn play_mount(spec: &Value) -> Value {
    let panel = root(&spec["root_before"]);
    let params = &spec["params"];
    let debug = DebugOverrides::from_params(
        params["state"].as_str(),
        params["error"].as_str(),
        params["empty"].as_str(),
    );
    let machine = Machine::new(Kind::Content, content_status::READY).ok();
    let dom: Rc<dyn PanelDom> = Rc::new(panel.clone());
    let mounted = mount(dom, machine, &debug, Rc::new(|_, _| {}));
    let mut trace = panel.take_trace();
    trace.push(format!("console.debug {}", mounted.line()));
    json!({
        "trace": trace,
        "root": panel.view(),
        "machine_status": mounted.machine.as_ref().map(|machine| machine.status()),
    })
}

#[test]
fn the_package_lists_are_those_of_the_script() {
    let vectors = load("ui_tri_state").unwrap();
    let want = &vectors["exports"];
    assert_eq!(want["version"], json!(VERSION));
    assert_eq!(want["states"], json!(STATES));
    assert_eq!(want["error_modes"], json!(ERROR_MODES));
    assert_eq!(want["empty_modes"], json!(EMPTY_MODES));
    assert_eq!(DEFAULT_STATE, "ready");
    assert_eq!(DEFAULT_ERROR_MODE, "unknown");
    assert_eq!(DEFAULT_EMPTY_MODE, "default");
}

#[test]
fn every_controller_writes_what_the_script_wrote_after_every_step() {
    let vectors = load("ui_tri_state").unwrap();
    let scenarios = vectors["controllers"].as_array().unwrap();
    assert!(scenarios.len() >= 300, "the recording is not a stub");
    let mut replay = Replay::new();
    for (index, spec) in scenarios.iter().enumerate() {
        let got = play_controller(spec);
        let want = spec["snapshots"].as_array().unwrap();
        assert_eq!(got.len(), want.len(), "scenario {index}");
        for (n, (got, want)) in got.iter().zip(want).enumerate() {
            let input = json!({
                "scenario": index,
                "step": n,
                "machine": spec["machine"],
                "root": spec["root"],
                "options": spec["options"],
                "on_action": spec["on_action"],
                "steps": &spec["steps"].as_array().unwrap()[..n],
            });
            replay.check("controller", &input, got, want);
        }
    }
    replay.finish("ui_tri_state controllers");
}

#[test]
fn the_mount_matches_the_bootstrap_for_every_address() {
    let vectors = load("ui_tri_state").unwrap();
    let mounts = vectors["mounts"].as_array().unwrap();
    assert!(mounts.len() >= 100, "the recording is not a stub");
    let mut replay = Replay::new();
    for spec in mounts {
        let got = play_mount(spec);
        let want = json!({
            "trace": spec["trace"],
            "root": spec["root"],
            "machine_status": spec["machine_status"],
        });
        let input = json!({"search": spec["search"], "root_before": spec["root_before"], "params": spec["params"]});
        replay.check("mount", &input, &got, &want);
    }
    replay.finish("ui_tri_state mounts");
}

#[test]
fn the_recording_reaches_the_overrides_and_the_quirks() {
    let vectors = load("ui_tri_state").unwrap();
    let mut seen = std::collections::HashMap::<&str, bool>::new();
    let mut mark = |name: &'static str, hit: bool| {
        *seen.entry(name).or_insert(false) |= hit;
    };
    for spec in vectors["mounts"].as_array().unwrap() {
        let asked = spec["params"]["state"].as_str();
        mark(
            "a debug state",
            asked.is_some_and(|state| {
                STATES.contains(&state) && spec["root"]["state"] == json!(state)
            }),
        );
        mark("a refused value", spec["params"]["state"] == json!("bogus"));
        mark(
            "a decoded value",
            spec["search"]
                .as_str()
                .is_some_and(|s| s.contains('%') || s.contains('+')),
        );
        mark(
            "the first of two values",
            spec["search"]
                .as_str()
                .is_some_and(|s| s.matches("aiia_tri_state=").count() == 2),
        );
    }
    for spec in vectors["controllers"].as_array().unwrap() {
        for snapshot in spec["snapshots"].as_array().unwrap() {
            let trace = snapshot["trace"].as_array().unwrap();
            let has = |line: &str| trace.iter().any(|item| item == line);
            mark(
                "a click on an action",
                trace
                    .iter()
                    .any(|item| item.as_str().is_some_and(|s| s.starts_with("action "))),
            );
            mark("a dispose", has("unlisten click"));
            mark("an error alert", has("attr role=alert"));
            mark("a refused state", snapshot["result"] == json!(false));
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
