//! Replays `contract/vectors/tasks_gap_state_machine.json`: what the Python module
//! `state_machine.py` does with the three tables, and the rules that `test_state_machine_gaps_r40.py`
//! reads: the kind of a machine, a second unsubscribe, a reset to a word that is no state, and a
//! kind that does not exist.
//!
//! Locks `tests/test_state_machine_gaps_r40.py`.
//!
//! The Rust machine is the port of the page script, which reads its list of listeners while it
//! calls them. The Python class calls a copy of the list. The recorded scripts never subscribe or
//! unsubscribe from inside a call, so the two agree on them.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use aiia_contract::vectors::{self, Replay};
use aiia_ui_core::state_machine::{Callback, Error, Kind, Machine, Unsubscribe};
use serde_json::{Value, json};

/// The class that Python raises, for an error of the Rust machine.
fn error_type(error: &Error) -> &'static str {
    match error {
        Error::InvalidTransition { .. } => "InvalidTransition",
        _ => "ValueError",
    }
}

/// `{"error": .., "names_the_word": ..}`. A word that Python writes in `repr` form is not looked
/// for, because the page writes it as it is. `want` says which words those are.
fn failure(error: &Error, word: &str, want: &Value) -> Value {
    let names = if want["names_the_word"].is_null() {
        Value::Null
    } else {
        Value::Bool(error.to_string().contains(word))
    };
    json!({"error": error_type(error), "names_the_word": names})
}

fn table_of(kind: Kind) -> Value {
    Value::Array(
        kind.transitions()
            .iter()
            .map(|(from, targets)| json!([from, targets]))
            .collect(),
    )
}

fn states_of(kind: Kind) -> Vec<&'static str> {
    kind.transitions().iter().map(|(from, _)| *from).collect()
}

fn targets_of(kind: Kind) -> Vec<&'static str> {
    let mut targets: Vec<&str> = kind
        .transitions()
        .iter()
        .flat_map(|(_, targets)| targets.iter().copied())
        .collect();
    targets.sort_unstable();
    targets.dedup();
    targets
}

fn calls_of(machine: &Rc<Machine>) -> Rc<RefCell<Vec<Value>>> {
    let calls: Rc<RefCell<Vec<Value>>> = Rc::default();
    let sink = Rc::clone(&calls);
    let listener: Callback = Rc::new(move |before, after| {
        sink.borrow_mut().push(json!([before, after]));
    });
    // The listener stays for the life of the machine, so the closure that removes it is not kept.
    let _ = machine.on_change(listener);
    calls
}

#[test]
fn the_tables_are_the_ones_of_python() {
    let data = vectors::load("tasks_gap_state_machine").expect("load vectors");
    let want = &data["tables"];
    let mut replay = Replay::new();
    let mut pairs = Vec::new();
    for kind in Kind::ALL {
        let name = kind.name();
        replay.check(
            "transitions",
            &json!(name),
            &table_of(kind),
            &want["transitions"][name],
        );
        replay.check(
            "copy of transitions",
            &json!(name),
            &table_of(kind),
            &want["copy_of_transitions"][name],
        );
        replay.check(
            "states",
            &json!(name),
            &json!(states_of(kind)),
            &want["states"][name],
        );
        replay.check(
            "flatten",
            &json!(name),
            &json!(targets_of(kind)),
            &want["flatten"][name],
        );
        pairs.extend(
            states_of(kind)
                .into_iter()
                .map(|state| json!([name, state])),
        );
    }
    replay.check(
        "pairs",
        &json!("all kinds"),
        &Value::Array(pairs),
        &want["pairs"],
    );
    replay.finish("tasks_gap_state_machine tables");
}

#[test]
fn a_kind_that_does_not_exist_has_no_targets() {
    let data = vectors::load("tasks_gap_state_machine").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["flatten"].as_array().expect("cases") {
        let kind = case["kind"].as_str().expect("kind");
        let got = match Kind::parse(kind) {
            Some(known) => json!({"ok": targets_of(known)}),
            None => match Machine::create(kind, "idle") {
                Err(error) => failure(&error, kind, &case["out"]),
                Ok(_) => json!({"ok": "a machine"}),
            },
        };
        replay.check("flatten_targets", &case["kind"], &got, &case["out"]);
    }
    replay.finish("tasks_gap_state_machine flatten");
}

#[test]
fn a_machine_starts_only_in_a_state_of_its_kind() {
    let data = vectors::load("tasks_gap_state_machine").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["create"].as_array().expect("cases") {
        let kind = case["kind"].as_str().expect("kind");
        let initial = case["initial"].as_str().expect("initial");
        let got = match Machine::create(kind, initial) {
            Ok(machine) => json!({"ok": [machine.kind().name(), machine.status()]}),
            Err(error) => {
                let word = if Kind::parse(kind).is_some() {
                    initial
                } else {
                    kind
                };
                failure(&error, word, &case["out"])
            }
        };
        replay.check("machine", &json!([kind, initial]), &got, &case["out"]);
    }
    replay.finish("tasks_gap_state_machine create");
}

#[test]
fn a_move_is_made_only_along_the_table() {
    let data = vectors::load("tasks_gap_state_machine").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["moves"].as_array().expect("cases") {
        let kind = case["kind"].as_str().expect("kind");
        let target = case["target"].as_str().expect("target");
        let machine =
            Machine::create(kind, case["initial"].as_str().expect("initial")).expect("a machine");
        let calls = calls_of(&machine);
        let out = match machine.transition(target) {
            Ok(()) => json!({"ok": null}),
            Err(error) => failure(&error, target, &case["out"]),
        };
        let got = json!([out, machine.status(), calls.borrow().clone()]);
        let want = json!([case["out"], case["status"], case["calls"]]);
        replay.check("move", &json!([kind, case["initial"], target]), &got, &want);
    }
    replay.finish("tasks_gap_state_machine moves");
}

#[test]
fn a_reset_is_refused_for_a_word_that_is_no_state_of_the_kind() {
    let data = vectors::load("tasks_gap_state_machine").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["resets"].as_array().expect("cases") {
        let kind = case["kind"].as_str().expect("kind");
        let to = case["to"].as_str().expect("to");
        let machine =
            Machine::create(kind, case["initial"].as_str().expect("initial")).expect("a machine");
        let calls = calls_of(&machine);
        let out = match machine.reset(to) {
            Ok(()) => json!({"ok": null}),
            Err(error) => failure(&error, to, &case["out"]),
        };
        let got = json!([out, machine.status(), calls.borrow().clone()]);
        let want = json!([case["out"], case["status"], case["calls"]]);
        replay.check("reset", &json!([kind, case["initial"], to]), &got, &want);
    }
    replay.finish("tasks_gap_state_machine resets");
}

#[test]
fn unsubscribing_twice_is_harmless_and_removes_only_its_own_listener() {
    let data = vectors::load("tasks_gap_state_machine").expect("load vectors");
    let mut replay = Replay::new();
    for case in data["unsubscribe"].as_array().expect("scripts") {
        let machine = Machine::create("content", "skeleton").expect("a machine");
        let calls: Rc<RefCell<Vec<Value>>> = Rc::default();
        let mut handles: HashMap<String, Unsubscribe> = HashMap::new();
        for step in case["script"].as_array().expect("script") {
            let (verb, argument) = (
                step[0].as_str().expect("verb"),
                step[1].as_str().expect("word"),
            );
            match verb {
                "on" => {
                    let sink = Rc::clone(&calls);
                    let name = argument.to_owned();
                    let listener: Callback = Rc::new(move |before, after| {
                        sink.borrow_mut().push(json!([name, before, after]));
                    });
                    handles.insert(argument.to_owned(), machine.on_change(listener));
                }
                "off" => {
                    if let Some(handle) = handles.get(argument) {
                        handle.call();
                    }
                }
                _ => machine.transition(argument).expect("a legal move"),
            }
        }
        let got = json!({
            "script": case["script"],
            "calls": calls.borrow().clone(),
            "raised": [],
            "status": machine.status(),
        });
        replay.check("script", &case["script"], &got, case);
    }
    replay.finish("tasks_gap_state_machine unsubscribe");
}
