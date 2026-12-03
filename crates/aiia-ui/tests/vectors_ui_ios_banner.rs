//! Replays the iOS hint against `ios_a2hs_hint.js`.
//!
//! The recorder is `tools/golden/js/ui_ios_banner.mjs`. It loads the real script into a vm with a
//! fake page, plays a list of steps and writes the lines that the page saw after each step: the
//! writes to `localStorage`, the flag on `window`, the request to the server and the banner (what
//! it says, that it fades in, that it goes). This test builds the same page from the doubles,
//! plays the same steps and compares the lines step by step.
//!
//! A line carries `t`, the milliseconds since the scenario began. Time moves one millisecond at a
//! time on both sides. How the banner is built from elements is not in the lines. The browser test
//! compares that against the DOM of the old page.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use aiia_contract::vectors::{Replay, load};
use aiia_ui::ios_hint::doubles::{FakeBannerView, FakeDevice};
use aiia_ui::ios_hint::{Hosts, IosHint};
use aiia_ui::seams::{Args, Seams, Translate};
use aiia_ui::{AppCtx, Env, Handles};
use aiia_ui_core::ios_hint::STORAGE_KEY;
use aiia_ui_core::lang::Lang;
use aiia_ui_web::http::{Http, HttpError, HttpFuture, HttpRequest, RoutedHttp};
use aiia_ui_web::notify::doubles::Trace;
use aiia_ui_web::storage::{MemoryStore, Store};
use leptos::reactive::owner::Owner;
use serde_json::{Map, Value, json};

const DISMISS_URL: &str = "/api/system/ios-a2hs-dismiss";
const PROBE_KEY: &str = "__aiia_ios_a2hs_probe__";

/// What `localStorage` does to a call, in the words of the recorder.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Ok,
    Blocked,
    ProbeFails,
    ProbeRemoveFails,
    ReadFails,
    WriteFails,
}

impl Mode {
    fn parse(word: &str) -> Self {
        match word {
            "ok" => Self::Ok,
            "blocked" => Self::Blocked,
            "probe_fails" => Self::ProbeFails,
            "probe_remove_fails" => Self::ProbeRemoveFails,
            "read_fails" => Self::ReadFails,
            "write_fails" => Self::WriteFails,
            other => panic!("unknown storage mode {other}"),
        }
    }
}

/// `localStorage`, with a line in the trace for each change that went through.
struct TraceStore {
    inner: Rc<MemoryStore>,
    trace: Trace,
    mode: Mode,
}

impl Store for TraceStore {
    fn get(&self, key: &str) -> Option<String> {
        if matches!(self.mode, Mode::Blocked | Mode::ReadFails) {
            return None;
        }
        self.inner.get(key)
    }

    fn set(&self, key: &str, value: &str) -> bool {
        let refused = match self.mode {
            Mode::Blocked => true,
            Mode::ProbeFails => key == PROBE_KEY,
            Mode::WriteFails => key == STORAGE_KEY,
            _ => false,
        };
        if refused || !self.inner.set(key, value) {
            return false;
        }
        self.trace
            .push(json!({"e": "storage", "op": "set", "key": key, "value": value}));
        true
    }

    fn remove(&self, key: &str) -> bool {
        let refused = match self.mode {
            Mode::Blocked => true,
            Mode::ProbeRemoveFails => key == PROBE_KEY,
            _ => false,
        };
        if refused || !self.inner.remove(key) {
            return false;
        }
        self.trace
            .push(json!({"e": "storage", "op": "remove", "key": key}));
        true
    }
}

/// `fetch`: a line at the moment of the call, then the answer of the routes.
struct TraceHttp {
    inner: Rc<RoutedHttp>,
    trace: Trace,
}

impl Http for TraceHttp {
    fn send(&self, request: HttpRequest) -> HttpFuture<'_> {
        self.trace.push(json!({
            "e": "http",
            "method": request.method.as_str(),
            "url": request.url,
            "keepalive": request.keepalive,
        }));
        self.inner.send(request)
    }
}

/// `AIIA_I18N.t` of the page: the text of a key, or the key. No table stands for a page without
/// `AIIA_I18N`, which answers with the key as well.
struct TableTranslate {
    texts: Rc<RefCell<Option<HashMap<String, String>>>>,
}

impl Translate for TableTranslate {
    fn lang(&self) -> Lang {
        Lang::DEFAULT
    }

    fn t(&self, key: &str, _args: Option<&Args>) -> String {
        self.texts
            .borrow()
            .as_ref()
            .and_then(|texts| texts.get(key).cloned())
            .unwrap_or_else(|| key.to_owned())
    }
}

fn table_of(value: &Value) -> Option<HashMap<String, String>> {
    value.as_object().map(|texts| {
        texts
            .iter()
            .map(|(key, text)| (key.clone(), text.as_str().expect("a text").to_owned()))
            .collect()
    })
}

struct Player {
    handles: Handles,
    device: Rc<FakeDevice>,
    view: Rc<FakeBannerView>,
    texts: Rc<RefCell<Option<HashMap<String, String>>>>,
    local: Rc<MemoryStore>,
    hint: IosHint,
    trace: Trace,
    /// Milliseconds since the scenario began.
    now: u32,
    lines: Vec<Value>,
    stamped: usize,
    _owner: Owner,
}

impl Player {
    fn new(defaults: &Map<String, Value>, overrides: &Map<String, Value>) -> Self {
        let mut spec = defaults.clone();
        for (key, value) in overrides {
            spec.insert(key.clone(), value.clone());
        }
        let trace = Trace::default();

        let device = Rc::new(FakeDevice::new(trace.clone()));
        *device.user_agent.borrow_mut() = spec["userAgent"].as_str().expect("an agent").to_owned();
        *device.platform.borrow_mut() = spec["platform"].as_str().expect("a platform").to_owned();
        device
            .max_touch_points
            .set(spec["maxTouchPoints"].as_f64().expect("a number"));
        device
            .navigator_standalone
            .set(spec["standalone"] == json!(true));
        device
            .display_standalone
            .set(spec["displayMode"] == json!("standalone"));
        device.flag.set(spec["flag"] == json!(true));

        let view = Rc::new(FakeBannerView::new(trace.clone()));
        view.stand_in.set(spec["existing"] == json!(true));

        let (mut env, handles) = Env::doubles();
        if let Some(raw) = spec["stored"].as_str() {
            assert!(handles.local.set(STORAGE_KEY, raw));
        }
        env.local = Rc::new(TraceStore {
            inner: Rc::clone(&handles.local),
            trace: trace.clone(),
            mode: Mode::parse(spec["storage"].as_str().expect("a storage mode")),
        });
        match spec["fetch"].as_str() {
            Some("ok") => {
                handles.http.answer(DISMISS_URL, 204, "");
            }
            _ => {
                handles.http.fail(
                    DISMISS_URL,
                    HttpError::Network {
                        url: DISMISS_URL.to_owned(),
                        reason: "offline".to_owned(),
                    },
                );
            }
        }
        env.http = Rc::new(TraceHttp {
            inner: Rc::clone(&handles.http),
            trace: trace.clone(),
        });

        let texts = Rc::new(RefCell::new(table_of(&spec["texts"])));
        let mut seams = Seams::doubles();
        seams.translate = Rc::new(TableTranslate {
            texts: Rc::clone(&texts),
        });

        let owner = Owner::new();
        let ctx = owner.with(|| AppCtx::new(env, seams));
        let hint = IosHint::new(
            ctx,
            Hosts {
                device: device.clone(),
                view: view.clone(),
            },
        );
        Self {
            local: Rc::clone(&handles.local),
            handles,
            device,
            view,
            texts,
            hint,
            trace,
            now: 0,
            lines: Vec::new(),
            stamped: 0,
            _owner: owner,
        }
    }

    /// Give the lines that came since the last stamp the current time.
    fn stamp(&mut self) {
        for mut line in self.trace.since(self.stamped) {
            if let Some(fields) = line.as_object_mut() {
                fields.insert("t".into(), self.now.into());
            }
            self.lines.push(line);
        }
        self.stamped = self.trace.len();
    }

    fn play(&mut self, step: &Value) {
        match step["op"].as_str().expect("an op") {
            "load" => self.hint.start(),
            "click" => self.view.tap_dismiss(),
            "flag" => self.device.flag.set(step["value"] == json!(true)),
            "standalone" => self
                .device
                .navigator_standalone
                .set(step["value"] == json!(true)),
            "texts" => *self.texts.borrow_mut() = table_of(&step["texts"]),
            "existing" => self.view.stand_in.set(step["present"] == json!(true)),
            "stored" => match step["raw"].as_str() {
                Some(raw) => assert!(self.local.set(STORAGE_KEY, raw)),
                None => assert!(self.local.remove(STORAGE_KEY)),
            },
            other => panic!("unknown step {other}"),
        }
    }

    /// Run one step and return the lines that it left.
    fn step(&mut self, step: &Value) -> Vec<Value> {
        let from = self.lines.len();
        if step["op"] == json!("advance") {
            for _ in 0..step["ms"].as_u64().expect("milliseconds") {
                self.handles.advance(1);
                self.now += 1;
                self.stamp();
            }
        } else {
            self.play(step);
            self.handles.settle();
            self.stamp();
        }
        self.lines[from..].to_vec()
    }
}

fn play(scenario: &Value, defaults: &Map<String, Value>) -> Vec<Vec<Value>> {
    let overrides = scenario["spec"].as_object().expect("a spec");
    let mut player = Player::new(defaults, overrides);
    scenario["steps"]
        .as_array()
        .expect("steps")
        .iter()
        .map(|step| player.step(step))
        .collect()
}

#[test]
fn every_line_after_every_step_matches_the_script() {
    let vectors = load("ui_ios_banner").unwrap();
    let defaults = vectors["defaults"].as_object().unwrap();
    let scenarios = vectors["scenarios"].as_array().unwrap();
    assert!(scenarios.len() >= 100, "the recording is not a stub");
    let mut replay = Replay::new();
    for scenario in scenarios {
        let name = scenario["name"].as_str().unwrap();
        let steps = scenario["steps"].as_array().unwrap();
        let want = scenario["lines"].as_array().unwrap();
        let got = play(scenario, defaults);
        assert_eq!(got.len(), want.len(), "{name}");
        for (n, (got, want)) in got.into_iter().zip(want).enumerate() {
            let input =
                json!({"scenario": name, "step": n, "op": &steps[n], "spec": &scenario["spec"]});
            replay.check("ios banner", &input, &Value::Array(got), want);
        }
    }
    replay.finish("ui_ios_banner scenarios");
}

/// Kinds of lines that the recording must reach: the code that makes them is then compared.
const KINDS: &[&str] = &[
    "banner open",
    "banner visible",
    "banner remove",
    "window set",
    "http",
    "storage set",
    "storage remove",
];

#[test]
fn the_recording_reaches_every_kind_of_line_and_both_outcomes() {
    // A recording that never reaches a rule would pass any code that skips the rule.
    let vectors = load("ui_ios_banner").unwrap();
    let mut kinds = BTreeSet::new();
    let (mut shown, mut never_shown, mut dismissed) = (0, 0, 0);
    for scenario in vectors["scenarios"].as_array().unwrap() {
        let mut opened = false;
        for step in scenario["lines"].as_array().unwrap() {
            for line in step.as_array().unwrap() {
                let mut kind = line["e"].as_str().unwrap().to_owned();
                if let Some(word) = line["op"].as_str() {
                    kind.push(' ');
                    kind.push_str(word);
                }
                opened |= kind == "banner open";
                dismissed += usize::from(kind == "window set");
                kinds.insert(kind);
            }
        }
        if opened {
            shown += 1;
        } else {
            never_shown += 1;
        }
    }
    for kind in KINDS {
        assert!(kinds.contains(*kind), "no scenario writes a line `{kind}`");
    }
    assert!(shown >= 40, "{shown} scenarios show the banner");
    assert!(never_shown >= 40, "{never_shown} scenarios never show it");
    assert!(dismissed >= 15, "{dismissed} dismissals");
}

#[test]
fn the_page_that_is_torn_down_leaves_no_banner_and_no_wait() {
    let vectors = load("ui_ios_banner").unwrap();
    let defaults = vectors["defaults"].as_object().unwrap();
    let mut player = Player::new(defaults, &Map::new());
    let guard = player.hint.shutdown_guard();
    player.step(&json!({"op": "load"}));
    player.step(&json!({"op": "advance", "ms": 1400}));
    assert_eq!(player.handles.scheduler.pending(), 1, "the wait is on");
    drop(guard);
    assert_eq!(player.handles.scheduler.pending(), 0, "the wait is gone");
    let lines = player.step(&json!({"op": "advance", "ms": 5000}));
    assert!(lines.is_empty(), "nothing shows after the teardown");
}

#[test]
fn a_dismissal_after_the_teardown_does_nothing() {
    let vectors = load("ui_ios_banner").unwrap();
    let defaults = vectors["defaults"].as_object().unwrap();
    let mut player = Player::new(defaults, &Map::new());
    let guard = player.hint.shutdown_guard();
    player.step(&json!({"op": "load"}));
    player.step(&json!({"op": "advance", "ms": 1600}));
    drop(guard);
    let lines = player.step(&json!({"op": "click"}));
    assert!(lines.is_empty(), "the click is ignored: {lines:?}");
}
