//! Replays `theme.js` against `aiia_ui::theme::Manager`.
//!
//! The recorder is `tools/golden/js/ui_theme.mjs`. It loads the real script in a vm with a fake
//! browser, runs a list of steps, and writes after each step the calls that reached the page
//! and the state of the page to `contract/vectors/ui_theme.json.gz`. This test makes the same
//! steps against the manager and a fake page, and compares both, step by step.

use std::collections::HashMap;
use std::rc::Rc;

use aiia_contract::vectors::{Replay, load};
use aiia_ui::theme::Manager;
use aiia_ui::theme::doubles::FakeThemeDom;
use aiia_ui_core::theme::{STORAGE_KEY, Theme};
use leptos::prelude::*;
use leptos::reactive::owner::Owner;
use serde_json::{Value, json};

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key]
        .as_str()
        .unwrap_or_else(|| panic!("{key} in {value}"))
}

fn table(value: &Value) -> Option<HashMap<String, String>> {
    value.as_object().map(|object| {
        object
            .iter()
            .map(|(key, text)| (key.clone(), text.as_str().unwrap_or_default().to_owned()))
            .collect()
    })
}

fn build(env: &Value) -> (Rc<FakeThemeDom>, Rc<Manager>) {
    let bound: Vec<bool> = env["buttons"]
        .as_array()
        .unwrap()
        .iter()
        .map(|button| button["bound"].as_bool().unwrap())
        .collect();
    let dom = Rc::new(FakeThemeDom::new(&bound, text(env, "meta") == "present"));
    if text(env, "match_media") == "modern" {
        dom.prefers.set(Some(env["light"].as_bool().unwrap()));
    }
    for (key, value) in env["storage"].as_object().unwrap() {
        dom.write_stored(key, value.as_str().unwrap());
    }
    let fail = text(env, "storage_fail");
    dom.fail_get.set(fail == "get" || fail == "both");
    dom.fail_set.set(fail == "set" || fail == "both");
    dom.set_table(table(&env["i18n"]));
    let manager = Manager::new(dom.clone(), RwSignal::new(Theme::Auto));
    (dom, manager)
}

/// The keys come in the order of the recorder, because `Replay` compares JSON text.
fn snapshot(dom: &FakeThemeDom, manager: &Manager) -> Value {
    let shown = dom.shown();
    json!({
        "trace": dom.take_trace(),
        "theme": manager.theme().as_str(),
        "effective": manager.effective(),
        "html": shown["html"],
        "meta": shown["meta"],
        "buttons": shown["buttons"],
    })
}

fn play(scenario: &Value) -> Vec<Value> {
    let env = &scenario["env"];
    let modern = text(env, "match_media") == "modern";
    let owner = Owner::new();
    let snapshots = owner.with(|| {
        let (dom, manager) = build(env);
        scenario["steps"]
            .as_array()
            .unwrap()
            .iter()
            .map(|step| {
                match text(step, "op") {
                    "init" => {
                        let default = step["options"]["defaultTheme"]
                            .as_str()
                            .map_or(Theme::Auto, Theme::from_stored);
                        manager.init(&default);
                    }
                    "toggle" => manager.toggle(),
                    "set_theme" => {
                        let theme = Theme::parse(text(step, "theme")).expect("a theme word");
                        manager.set(theme);
                    }
                    "click" => {
                        dom.fire_click(usize::try_from(step["button"].as_u64().unwrap()).unwrap())
                    }
                    "system" => {
                        let matches = step["matches"].as_bool().unwrap();
                        if modern {
                            dom.prefers.set(Some(matches));
                        }
                        dom.fire_system(matches);
                    }
                    "storage_event" => {
                        let key = text(step, "key");
                        let value = step["new_value"].as_str();
                        if key == STORAGE_KEY
                            && let Some(value) = value
                        {
                            dom.write_stored(STORAGE_KEY, value);
                        }
                        dom.fire_storage(Some(key), value);
                    }
                    "langchange" => {
                        if env["i18n"].is_object() {
                            dom.set_table(table(&step["table"]));
                        }
                        dom.fire_language();
                    }
                    "set_light" => {
                        if modern {
                            dom.prefers.set(Some(step["matches"].as_bool().unwrap()));
                        }
                    }
                    "external_write" => dom.write_stored(STORAGE_KEY, text(step, "value")),
                    other => panic!("unknown step {other}"),
                }
                snapshot(&dom, &manager)
            })
            .collect()
    });
    owner.cleanup();
    snapshots
}

#[test]
fn every_snapshot_after_every_step_matches_the_script() {
    let vectors = load("ui_theme").unwrap();
    assert_eq!(vectors["storage_key"], json!(STORAGE_KEY));
    let scenarios = vectors["scenarios"].as_array().unwrap();
    assert!(scenarios.len() >= 200, "the recording is not a stub");
    let mut replay = Replay::new();
    for (index, scenario) in scenarios.iter().enumerate() {
        let steps = scenario["steps"].as_array().unwrap();
        let want = scenario["snapshots"].as_array().unwrap();
        let got = play(scenario);
        assert_eq!(got.len(), want.len(), "scenario {index}");
        for (n, (got, want)) in got.iter().zip(want).enumerate() {
            // The input names the scenario and the steps up to this one, so that a failure can
            // be reproduced by hand.
            let input = json!({"scenario": index, "env": scenario["env"], "step": n, "steps": &steps[..=n]});
            replay.check("theme", &input, got, want);
        }
    }
    replay.finish("ui_theme scenarios");
}

#[test]
fn the_recording_reaches_the_rules_and_the_quirks() {
    // A recording that never leaves `auto` or never meets a stored text that is no theme would
    // pass an implementation that checks too much.
    let vectors = load("ui_theme").unwrap();
    let mut seen: HashMap<&str, bool> = HashMap::new();
    let mut mark = |name: &'static str, hit: bool| {
        let entry = seen.entry(name).or_insert(false);
        *entry |= hit;
    };
    for scenario in vectors["scenarios"].as_array().unwrap() {
        for snapshot in scenario["snapshots"].as_array().unwrap() {
            let theme = snapshot["theme"].as_str().unwrap();
            let trace: Vec<&str> = snapshot["trace"]
                .as_array()
                .unwrap()
                .iter()
                .map(|line| line.as_str().unwrap())
                .collect();
            mark("light", theme == "light");
            mark("dark", theme == "dark");
            mark("auto", theme == "auto");
            mark(
                "a text that is no theme",
                !["light", "dark", "auto"].contains(&theme),
            );
            mark("meta made", trace.contains(&"meta.create"));
            mark("a failed save", trace.contains(&"warn save"));
            mark("no data-theme", trace.contains(&"html.remove data-theme"));
            mark(
                "a button bound",
                trace.contains(&"btn0.attr data-theme-bound=true"),
            );
            mark("an empty label", trace.contains(&"btn0.attr aria-label="));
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
