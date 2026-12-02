//! `contract/vectors/mdns_lifecycle.json.gz`: publishing, withdrawing and refreshing.
//!
//! A scenario is plain data: a host, settings, a network, scripts for the responders that will
//! be built, and steps. The recorder ran each one through `MdnsMixin` with a fake `Zeroconf`.
//! Here the same scenario runs through the Rust [`Lifecycle`] with a fake publisher, and the
//! two lists of what happened, in order, must be equal: every call to the responder with its
//! exact record, every log line, every printed line, and the state after each step.

use std::sync::Arc;

use ai_intervention_agent::service::mdns::fakes::{
    FakePublisher, FakeSettings, RegisterScript, ResponderScript, ScriptedNetwork,
};
use ai_intervention_agent::service::mdns::{
    CloseError, Console, Lifecycle, MdnsOutcome, MdnsSettings, OpenError, Publisher, RefreshReason,
    RegisterError, Responder, ServiceRecord, StopSignal,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::{Value, json};

use super::support::{
    Timeline, cards_from_json, cases, optional_snapshot_to_json, record_to_json, text,
};

/// A publisher that notes each call on the timeline, then lets a scripted fake answer.
struct TimelinePublisher {
    timeline: Timeline,
    inner: FakePublisher,
}

struct TimelineResponder {
    timeline: Timeline,
    inner: Box<dyn Responder>,
}

impl Publisher for TimelinePublisher {
    fn open(&self) -> Result<Box<dyn Responder>, OpenError> {
        self.timeline.push(json!(["zc", "new"]));
        let inner = self.inner.open()?;
        Ok(Box::new(TimelineResponder {
            timeline: self.timeline.clone(),
            inner,
        }))
    }
}

impl Responder for TimelineResponder {
    fn register(&mut self, record: &ServiceRecord) -> Result<(), RegisterError> {
        self.timeline
            .push(json!(["zc", "register", record_to_json(record)]));
        self.inner.register(record)
    }

    fn unregister(&mut self, record: &ServiceRecord) -> Result<(), CloseError> {
        self.timeline
            .push(json!(["zc", "unregister", record_to_json(record)]));
        self.inner.unregister(record)
    }

    fn close(&mut self) -> Result<(), CloseError> {
        self.timeline.push(json!(["zc", "close"]));
        self.inner.close()
    }
}

struct TimelineConsole {
    timeline: Timeline,
}

impl Console for TimelineConsole {
    fn print_line(&self, line: &str) {
        self.timeline.push(json!(["print", line]));
    }
}

fn settings_from_json(value: &Value) -> MdnsSettings {
    MdnsSettings::from_object(value.as_object().expect("settings are an object"))
}

fn responder_script(value: &Value) -> ResponderScript {
    let optional = |key: &str| value[key].as_str().map(str::to_owned);
    ResponderScript {
        open_error: optional("open_error"),
        register: match &value["register"] {
            Value::String(how) if how == "ok" => RegisterScript::Succeeds,
            Value::String(how) if how == "name_taken" => RegisterScript::NameTaken,
            Value::Object(how) => {
                RegisterScript::Fails(text(&how["fail"], "failure text").to_owned())
            }
            other => panic!("unknown register script {other}"),
        },
        unregister_error: optional("unregister_error"),
        close_error: optional("close_error"),
    }
}

fn reason(name: &str) -> RefreshReason {
    match name {
        "network" => RefreshReason::Network,
        "wake" => RefreshReason::Wake,
        "retry" => RefreshReason::Retry,
        other => panic!("unknown refresh reason {other}"),
    }
}

fn outcome_json(outcome: MdnsOutcome) -> Value {
    json!(outcome.as_str())
}

/// The world of one scenario and the Rust code that runs in it.
struct Run {
    timeline: Timeline,
    lifecycle: Lifecycle,
    network: Arc<ScriptedNetwork>,
    settings: Arc<FakeSettings>,
    publisher: Arc<TimelinePublisher>,
}

impl Run {
    fn new(spec: &Value) -> Self {
        let timeline = Timeline::new();
        let net = &spec["network"];
        let network = Arc::new(ScriptedNetwork::new(
            cards_from_json(&net["cards"]),
            net["route"].as_str().map(str::to_owned),
        ));
        let settings = Arc::new(FakeSettings::new(settings_from_json(&spec["settings"])));
        settings.set_config_file(spec["config_file"].as_str().map(str::to_owned));
        let publisher = Arc::new(TimelinePublisher {
            timeline: timeline.clone(),
            inner: FakePublisher::new(),
        });
        for script in spec["zeroconf"].as_array().expect("zeroconf queue") {
            publisher.inner.script(responder_script(script));
        }
        let port = u16::try_from(spec["port"].as_u64().expect("port")).expect("a port");
        let lifecycle = Lifecycle::new(text(&spec["host"], "host"), port, settings.clone())
            .with_publisher(publisher.clone())
            .with_network(network.clone())
            .with_console(Arc::new(TimelineConsole {
                timeline: timeline.clone(),
            }));
        Self {
            timeline,
            lifecycle,
            network,
            settings,
            publisher,
        }
    }

    fn step(&self, step: &Value) -> Value {
        let (key, argument) = step
            .as_object()
            .and_then(|object| object.iter().next())
            .expect("a step has one key");
        match key.as_str() {
            "publish" => return outcome_json(self.lifecycle.publish(None)),
            "publish_with" => {
                let given = settings_from_json(argument);
                return outcome_json(self.lifecycle.publish(Some(&given)));
            }
            "refresh" => {
                return outcome_json(self.lifecycle.refresh(reason(text(argument, "reason"))));
            }
            "teardown" => self.lifecycle.teardown(),
            "shut_down" => self.lifecycle.shut_down(),
            "stop_flag" => {
                let signal = argument.as_bool().expect("flag").then(|| {
                    let signal = StopSignal::new();
                    signal.set();
                    signal
                });
                self.lifecycle.set_stop_signal(signal);
            }
            "network" => {
                self.network.set_cards(cards_from_json(&argument["cards"]));
                self.network
                    .set_route(argument["route"].as_str().map(str::to_owned));
            }
            "listing_fails" => {
                let fails = argument.as_bool().expect("flag");
                self.network.fail_cards_from(fails.then_some(1));
                self.network.reset_calls();
            }
            "zeroconf" => self.publisher.inner.script(responder_script(argument)),
            "settings" => self.settings.set(settings_from_json(argument)),
            "settings_error" => self
                .settings
                .fail_with(argument.as_str().map(str::to_owned)),
            "config_file" => self
                .settings
                .set_config_file(argument.as_str().map(str::to_owned)),
            other => panic!("unknown step {other}"),
        }
        Value::Null
    }

    fn state(&self, result: Value) -> Value {
        let (kind, basis) = self.lifecycle.phase();
        let view = self.lifecycle.view();
        json!({
            "result": result,
            "phase": [kind.as_str(), optional_snapshot_to_json(basis.as_ref())],
            "active": view.active,
            "hostname": view.hostname,
            "publish_ip": view.publish_ip,
            "published_from": optional_snapshot_to_json(view.published_from.as_ref()),
            "failed_on": optional_snapshot_to_json(view.failed_on.as_ref()),
            "failures": view.failures,
        })
    }

    fn run(&self, spec: &Value) -> Vec<Value> {
        for (index, step) in spec["steps"].as_array().expect("steps").iter().enumerate() {
            self.timeline.push(json!(["step", index]));
            let result = self.step(step);
            self.timeline.push(json!(["state", self.state(result)]));
        }
        self.timeline.take()
    }
}

/// Where two timelines part, as the same shape on both sides. Equal timelines give `null`
/// twice. A whole timeline is too long for the report to show the difference.
fn first_difference(got: &[Value], want: &[Value]) -> (Value, Value) {
    let at = got
        .iter()
        .zip(want)
        .position(|(rust, python)| rust != python)
        .or_else(|| (got.len() != want.len()).then_some(got.len().min(want.len())));
    match at {
        None => (Value::Null, Value::Null),
        Some(at) => (
            json!({"at": at, "event": got.get(at)}),
            json!({"at": at, "event": want.get(at)}),
        ),
    }
}

#[test]
fn publishing_acts_like_python_in_every_scenario() {
    let data = vectors::load("mdns_lifecycle").expect("load the mdns_lifecycle vectors");
    let mut replay = Replay::new();
    for case in cases(&data, "scenarios") {
        let spec = &case["spec"];
        let run = Run::new(spec);
        let _capture = run.timeline.capture_logs();
        let got = run.run(spec);
        let want = case["timeline"].as_array().expect("a timeline");
        let (got, want) = first_difference(&got, want);
        replay.check("scenario", &spec["name"], &got, &want);
    }
    replay.finish("mdns_lifecycle scenarios");
}
