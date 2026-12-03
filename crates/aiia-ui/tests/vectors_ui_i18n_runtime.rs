//! Replays the runtime of `i18n.js` against `aiia_ui::i18n::I18n`.
//!
//! The recorder is `tools/golden/js/ui_i18n_runtime.mjs`. It loads the real `i18n.js` (and the real
//! `_handleLanguageSelectChange` of `settings-manager.js`) in a vm with a fake `fetch` that can hold
//! an answer, runs scripted scenarios, and writes a snapshot of everything visible after each
//! step to `contract/vectors/ui_i18n_runtime.json.gz`. This test makes the same steps with the
//! fake page, the routed `Http` double and the manual spawner, and compares the snapshots one by
//! one.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use aiia_contract::vectors::{Replay, load};
use aiia_ui::app_ctx::{AppCtx, Handles};
use aiia_ui::i18n::doubles::{FakeLangPage, FakeNode};
use aiia_ui::i18n::{DETECT_KEY, I18n, InitOptions, PAGE_LANGUAGE_KEY};
use aiia_ui_core::i18n::Translator;
use aiia_ui_core::intl::NoIntl;
use aiia_ui_core::lang::normalize;
use aiia_ui_web::http::HttpError;
use aiia_ui_web::storage::Store;
use leptos::reactive::owner::Owner;
use serde_json::{Map, Value, json};

struct World {
    ctx: AppCtx,
    handles: Handles,
    page: Rc<FakeLangPage>,
    nodes: Vec<Rc<FakeNode>>,
    i18n: I18n,
    saved: Rc<RefCell<Vec<String>>>,
    /// What the steps that wait for something gave back, by the index of the step.
    outcomes: Rc<RefCell<BTreeMap<usize, Value>>>,
}

fn optional(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

fn world(spec: &Value, initial_text: &str, initial_html: &str) -> World {
    let (ctx, handles) = AppCtx::for_tests();
    let page = Rc::new(FakeLangPage::default());
    let hints = &spec["hints"];
    *page.query.borrow_mut() = optional(&hints["query"]);
    *page.global.borrow_mut() = optional(&hints["global"]);
    *page.navigator.borrow_mut() = optional(&hints["navigator"]);
    if let Some(stored) = hints["stored"].as_str() {
        handles.local.set(DETECT_KEY, stored);
    }

    let nodes: Vec<Rc<FakeNode>> = spec["nodes"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|attrs| {
            let pairs: Vec<(&str, &str)> = attrs
                .as_object()
                .unwrap()
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_str().unwrap()))
                .collect();
            let node = FakeNode::with_attrs(&pairs, initial_text);
            *node.html.borrow_mut() = initial_html.to_owned();
            node
        })
        .collect();
    page.nodes.borrow_mut().extend(nodes.iter().cloned());

    if let Some(routes) = spec["routes"].as_object() {
        for (url, rule) in routes {
            if rule["fail"] == json!(true) {
                handles.http.fail(
                    url,
                    HttpError::Network {
                        url: url.clone(),
                        reason: "network error".to_owned(),
                    },
                );
            } else {
                let status = u16::try_from(rule["status"].as_u64().unwrap()).unwrap();
                handles
                    .http
                    .answer(url, status, rule["body"].as_str().unwrap());
            }
            if rule["hold"] == json!(true) {
                handles.http.hold(url);
            }
        }
    }

    let versions: BTreeMap<String, String> = spec["versions"]
        .as_object()
        .map(|map| {
            map.iter()
                .map(|(lang, version)| (lang.clone(), version.as_str().unwrap().to_owned()))
                .collect()
        })
        .unwrap_or_default();
    let i18n = I18n::for_ctx(
        &ctx,
        page.clone(),
        Box::new(Translator::new(NoIntl)),
        versions,
    );
    let saved = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&saved);
    i18n.after_switch(move |event| sink.borrow_mut().push(event.value.clone()));
    World {
        ctx,
        handles,
        page,
        nodes,
        i18n,
        saved,
        outcomes: Rc::default(),
    }
}

fn run(world: &World, index: usize, step: &Value) {
    let i18n = &world.i18n;
    let text = |key: &str| {
        step[key]
            .as_str()
            .unwrap_or_else(|| panic!("{key} in {step}"))
    };
    let slot = index;
    let outcomes = Rc::clone(&world.outcomes);
    match text("op") {
        "register" => i18n.register_locale(text("lang"), step["data"].clone()),
        "init" => {
            let options = InitOptions {
                lang: step.get("lang").and_then(Value::as_str).map(str::to_owned),
                locale_base_url: step.get("base").and_then(Value::as_str).map(str::to_owned),
                translate_dom: step["translate"].as_bool().unwrap(),
            };
            let i18n = i18n.clone();
            world.ctx.spawner().spawn(Box::pin(async move {
                i18n.init(options).await;
                outcomes.borrow_mut().insert(slot, json!("done"));
            }));
        }
        "set_lang" => {
            i18n.set_lang(text("lang"));
        }
        "load" => {
            let load = i18n.load_locale(normalize(text("lang")));
            world.ctx.spawner().spawn(Box::pin(async move {
                let ok = load.await;
                outcomes.borrow_mut().insert(slot, json!(ok));
            }));
        }
        "ensure" => {
            let load = i18n.ensure_default_locale();
            world.ctx.spawner().spawn(Box::pin(async move {
                let ok = load.await;
                outcomes.borrow_mut().insert(slot, json!(ok));
            }));
        }
        "t" => {
            outcomes
                .borrow_mut()
                .insert(slot, json!(i18n.t(text("key"))));
        }
        "translate" => i18n.translate_dom(),
        "switch" => i18n.switch_in_background(text("value").to_owned()),
        "release" => {
            world.handles.http.release(text("url"));
        }
        other => panic!("unknown step {other}"),
    }
}

fn node_state(node: &FakeNode) -> Value {
    json!({
        "text": *node.text.borrow(),
        "html": *node.html.borrow(),
        "props": node.props.borrow().clone(),
        "attrs": node.written_attrs.borrow().clone(),
    })
}

fn snapshot(world: &World) -> Value {
    let (html_lang, html_dir) = world.page.html.borrow().clone();
    let codes = |langs: Vec<aiia_ui_core::lang::Lang>| -> Vec<&'static str> {
        langs.iter().map(|lang| lang.code()).collect()
    };
    json!({
        "lang": world.i18n.lang().code(),
        "langs": codes(world.i18n.available()),
        "html": {"lang": html_lang, "dir": html_dir},
        "stored": world.handles.local.get(PAGE_LANGUAGE_KEY),
        "nodes": world.nodes.iter().map(|node| node_state(node)).collect::<Vec<_>>(),
        "requests": world
            .handles
            .http
            .requests()
            .iter()
            .map(|request| request.url.clone())
            .collect::<Vec<_>>(),
        "announced": codes(world.page.announced.borrow().clone()),
        "saved": world.saved.borrow().clone(),
        "outcomes": Value::Object(
            world
                .outcomes
                .borrow()
                .iter()
                .map(|(index, outcome)| (index.to_string(), outcome.clone()))
                .collect(),
        ),
    })
}

fn play(spec: &Value, initial_text: &str, initial_html: &str) -> Vec<Value> {
    let owner = Owner::new();
    let mut trace = owner.with(|| {
        let world = world(spec, initial_text, initial_html);
        let mut trace = Vec::new();
        for (index, step) in spec["steps"].as_array().unwrap().iter().enumerate() {
            run(&world, index, step);
            world.handles.settle();
            trace.push(snapshot(&world));
        }
        trace
    });
    owner.cleanup();
    if spec["record"] == json!("last") {
        trace.drain(..trace.len() - 1);
    }
    trace
}

/// The paths where two snapshots differ, so that a failure shows the key before the long values.
fn differences(path: &str, got: &Value, want: &Value, out: &mut Vec<String>) {
    match (got, want) {
        (Value::Object(got), Value::Object(want)) => {
            if got == want && !got.keys().eq(want.keys()) {
                let keys = |map: &Map<String, Value>| map.keys().cloned().collect::<Vec<_>>();
                out.push(format!(
                    "{path}: key order rust {:?} python {:?}",
                    keys(got),
                    keys(want)
                ));
            }
            for key in got.keys().chain(want.keys()) {
                let here = format!("{path}.{key}");
                let (got, want) = (got.get(key), want.get(key));
                if got != want && !out.iter().any(|seen| seen.starts_with(&here)) {
                    differences(
                        &here,
                        got.unwrap_or(&Value::Null),
                        want.unwrap_or(&Value::Null),
                        out,
                    );
                }
            }
        }
        (Value::Array(got), Value::Array(want)) if got.len() == want.len() => {
            for (n, (got, want)) in got.iter().zip(want).enumerate() {
                if got != want {
                    differences(&format!("{path}[{n}]"), got, want, out);
                }
            }
        }
        _ if got != want => out.push(format!("{path}: rust {got} python {want}")),
        _ => {}
    }
}

fn replay_family(family: &str) {
    let vectors = load("ui_i18n_runtime").unwrap();
    let initial_text = vectors["initial_text"].as_str().unwrap();
    let initial_html = vectors["initial_html"].as_str().unwrap();
    let specs = vectors[family].as_array().unwrap();
    assert!(specs.len() >= 250, "the recording is not a stub");
    let mut replay = Replay::new();
    for spec in specs {
        let want = spec["trace"].as_array().unwrap();
        let got = play(spec, initial_text, initial_html);
        assert_eq!(got.len(), want.len(), "{}", spec["name"]);
        let steps = spec["steps"].as_array().unwrap();
        let first = steps.len() - want.len();
        for (n, (got, want)) in got.iter().zip(want).enumerate() {
            // The input names the scenario and the steps up to this one, so a failure can be
            // reproduced by hand.
            let mut differs = Vec::new();
            differences("", got, want, &mut differs);
            let input = json!({
                "differs": differs,
                "scenario": spec["name"],
                "step": first + n,
                "hints": spec["hints"],
                "versions": spec["versions"],
                "routes": spec["routes"],
                "nodes": spec["nodes"],
                "steps": &steps[..=first + n],
            });
            replay.check(family, &input, got, want);
        }
    }
    replay.finish(&format!("ui_i18n_runtime {family}"));
}

#[test]
fn tables_keys_and_the_translation_pass_match_the_script() {
    replay_family("tables");
}

#[test]
fn loading_init_and_the_language_switch_match_the_script() {
    replay_family("flows");
}

#[test]
fn the_recording_reaches_the_rules_that_the_port_has_to_keep() {
    // A recording that never fetches, never fails and never overtakes a switch would pass any
    // implementation. Each flag below is one thing that a wrong port would get wrong.
    let vectors = load("ui_i18n_runtime").unwrap();
    let initial_text = vectors["initial_text"].as_str().unwrap();
    let initial_html = vectors["initial_html"].as_str().unwrap();
    let mut seen: BTreeMap<&str, bool> = BTreeMap::new();
    let mut mark = |name: &'static str, hit: bool| {
        *seen.entry(name).or_insert(false) |= hit;
    };

    for spec in vectors["tables"].as_array().unwrap() {
        let last = spec["trace"].as_array().unwrap().last().unwrap();
        for node in last["nodes"].as_array().unwrap() {
            mark("a node got html", node["html"] != json!(initial_html));
            mark("a node got text", node["text"] != json!(initial_text));
            mark("a title was written", node["props"]["title"].is_string());
            mark("a value was written", node["props"]["value"].is_string());
            mark(
                "an aria-label was written",
                node["attrs"]["aria-label"].is_string(),
            );
        }
        let outcomes = last["outcomes"].as_object().unwrap();
        let steps = spec["steps"].as_array().unwrap();
        for (index, step) in steps.iter().enumerate() {
            if step["op"] == json!("t") {
                let got = &outcomes[&index.to_string()];
                mark("t gave the key back", got == &step["key"]);
                mark("t gave a translation", got != &step["key"]);
            }
        }
        mark(
            "a table was ignored",
            last["langs"].as_array().unwrap().is_empty(),
        );
        mark("two tables", last["langs"].as_array().unwrap().len() >= 2);
    }

    for spec in vectors["flows"].as_array().unwrap() {
        let trace = spec["trace"].as_array().unwrap();
        let last = trace.last().unwrap();
        let requests: Vec<&str> = last["requests"]
            .as_array()
            .unwrap()
            .iter()
            .map(|url| url.as_str().unwrap())
            .collect();
        mark(
            "a version was encoded",
            requests.iter().any(|url| url.contains("%20")),
        );
        mark(
            "pseudo has its own path",
            requests.iter().any(|url| url.contains("/_pseudo/")),
        );
        mark(
            "one url was asked twice",
            requests
                .iter()
                .enumerate()
                .any(|(i, url)| requests[..i].contains(url)),
        );
        mark("nothing was asked", requests.is_empty());
        let outcomes = last["outcomes"].as_object().unwrap();
        mark(
            "a load failed",
            outcomes.values().any(|v| v == &json!(false)),
        );
        mark(
            "a load worked",
            outcomes.values().any(|v| v == &json!(true)),
        );
        let switches = spec["steps"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|step| step["op"] == json!("switch"))
            .count();
        let announced = last["announced"].as_array().unwrap().len();
        mark("a switch was overtaken", announced < switches);
        mark("a switch was announced", announced > 0);
        mark(
            "auto was saved",
            last["saved"].as_array().unwrap().contains(&json!("auto")),
        );
        mark(
            "a language page was set before the file came",
            trace
                .iter()
                .any(|snapshot| snapshot["lang"] != json!("en") && snapshot["langs"] == json!([])),
        );
        mark(
            "the page stayed in English after a switch",
            announced > 0 && last["lang"] == json!("en"),
        );
        mark(
            "an init was still waiting",
            trace.iter().any(|snapshot| {
                let outcomes = snapshot["outcomes"].as_object().unwrap();
                spec["steps"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .enumerate()
                    .any(|(i, step)| {
                        step["op"] == json!("init") && !outcomes.contains_key(&i.to_string())
                    })
            }),
        );
    }

    let missing: Vec<&str> = seen
        .iter()
        .filter(|(_, hit)| !**hit)
        .map(|(name, _)| *name)
        .collect();
    assert!(missing.is_empty(), "the recording never shows: {missing:?}");
}
