//! The language save queue of the settings page against the old script.
//!
//! `tests/test_language_route_says_when_the_file_cannot_take_the_change_r1069.py`, the page half:
//! what the page sends when the reader chooses a language, when it says that the file was not
//! written, and when it stays quiet. `tools/golden/js/gap_page_c_language.mjs` runs the real
//! `settings-manager.js` and its minified copy over 150 scripts of choices and answers. This file
//! plays the same scripts on the Rust manager and compares what was sent, what was said, what the
//! page holds and whether the queue is free at the end.
//!
//! The double keeps every request until a step answers it, as the fake `fetch` of the Python
//! tests does. A request that never arrives is a network error. An answer with no `json` method
//! has no counterpart in a typed answer, so it is an answer with an empty body, which cannot be
//! read either.

use std::task::Poll;

use aiia_contract::vectors::{Replay, load};
use aiia_ui_web::http::{Body, Http, HttpFuture, HttpRequest, HttpResponse};

use super::*;
use crate::app_ctx::Env;
use crate::seams::Seams;

type Answer = Result<HttpResponse, HttpError>;

/// Every request waits for a step to answer it.
#[derive(Default)]
struct Held {
    urls: RefCell<Vec<String>>,
    bodies: RefCell<Vec<Value>>,
    slots: RefCell<Vec<Rc<RefCell<Option<Answer>>>>>,
}

impl Http for Held {
    fn send(&self, request: HttpRequest) -> HttpFuture<'_> {
        let body = match &request.body {
            Body::Json(text) => serde_json::from_str(text).unwrap_or(Value::Null),
            _ => Value::Null,
        };
        self.urls.borrow_mut().push(request.url);
        self.bodies.borrow_mut().push(body);
        let slot = Rc::new(RefCell::new(None));
        self.slots.borrow_mut().push(Rc::clone(&slot));
        Box::pin(std::future::poll_fn(move |_| {
            match slot.borrow_mut().take() {
                Some(answer) => Poll::Ready(answer),
                None => Poll::Pending,
            }
        }))
    }
}

impl Held {
    fn answer(&self, call: usize, answer: Answer) {
        let slots = self.slots.borrow();
        let slot = slots
            .get(call)
            .unwrap_or_else(|| panic!("the page sent no request number {call}"));
        *slot.borrow_mut() = Some(answer);
    }

    fn sent(&self) -> usize {
        self.urls.borrow().len()
    }
}

/// A settings manager on a page that holds no dialog, over a double that holds the requests.
struct Page {
    _owner: Owner,
    handles: Handles,
    http: Rc<Held>,
    page: Rc<FakePage>,
    manager: Rc<Manager>,
    status: Rc<RecordingStatus>,
}

fn page() -> Page {
    let owner = Owner::new();
    let http = Rc::new(Held::default());
    let (mut env, handles) = Env::doubles();
    env.http = http.clone();
    let ctx = owner.with(|| AppCtx::new(env, Seams::doubles()));
    let status = Rc::new(RecordingStatus::default());
    let text = Rc::new(EchoTranslate::default());
    ctx.update_seams(|seams| {
        seams.status = status.clone();
        seams.translate = text.clone();
    });
    let page = FakePage::with_dialog();
    let manager = Manager::new(ctx, page.clone());
    Page {
        _owner: owner,
        handles,
        http,
        page,
        manager,
        status,
    }
}

impl Page {
    /// The reader picks a language, and the page runs what runs after a switch.
    fn choose(&self, language: &str) {
        self.manager.after_language_switch(&SwitchEvent {
            value: language.to_owned(),
            lang: Lang::En,
        });
        self.handles.settle();
    }

    fn statuses(&self) -> Vec<Value> {
        self.status
            .messages
            .borrow()
            .iter()
            .map(|(message, kind)| json!([message, kind.as_str()]))
            .collect()
    }
}

fn number(step: &Value, name: &str) -> usize {
    step[name]
        .as_u64()
        .and_then(|value| usize::try_from(value).ok())
        .unwrap_or_else(|| panic!("the step has no number {name}: {step}"))
}

fn word<'a>(step: &'a Value, name: &str) -> &'a str {
    step[name]
        .as_str()
        .unwrap_or_else(|| panic!("the step has no text {name}: {step}"))
}

/// What the page did with one script, in the shape that the recorder writes.
fn play(steps: &[Value]) -> Value {
    let rig = page();
    let mut looks = Vec::new();
    for step in steps {
        match word(step, "op") {
            "choose" => rig.choose(word(step, "language")),
            "answer" => {
                let status = u16::try_from(number(step, "status")).expect("an HTTP status");
                let body = if step["no_json"] == json!(true) {
                    ""
                } else {
                    word(step, "text")
                };
                rig.http
                    .answer(number(step, "call"), Ok(HttpResponse::new(status, body)));
                rig.handles.settle();
            }
            "reject" => {
                rig.http.answer(
                    number(step, "call"),
                    Err(HttpError::Network {
                        url: LANGUAGE.to_owned(),
                        reason: "network down".to_owned(),
                    }),
                );
                rig.handles.settle();
            }
            // The page settles at every step here, so these two are the same wait.
            "flush" | "drain" => rig.handles.settle(),
            "look" => looks.push(json!({
                "label": word(step, "label"),
                "statuses": rig.statuses().len(),
                "requests": rig.http.sent(),
            })),
            other => panic!("unknown step {other}"),
        }
    }
    let held = rig.page.config_lang();
    let warned = rig
        .page
        .warnings()
        .iter()
        .filter(|line| line.starts_with("Persist language preference failed:"))
        .count();
    let settled = (
        rig.http.urls.borrow().clone(),
        rig.http.bodies.borrow().clone(),
        rig.statuses(),
    );
    // The queue is free when a new choice goes out at once.
    rig.choose("zh-TW");
    json!({
        "urls": settled.0,
        "bodies": settled.1,
        "statuses": settled.2,
        "held": held,
        "warned": warned,
        "looks": looks,
        "probe": {
            "requests": rig.http.sent(),
            "body": rig.http.bodies.borrow().last().cloned().unwrap_or(Value::Null),
        },
    })
}

#[test]
fn the_page_sends_says_and_keeps_quiet_as_the_old_script_does() {
    let data = load("gap_page_c_language").expect("load vectors");
    let mut replay = Replay::new();
    let mut scripts = 0;
    for section in ["single", "route", "pairs", "triples", "rounds"] {
        let cases = data[section]
            .as_array()
            .unwrap_or_else(|| panic!("vector set {section} is missing"));
        for case in cases {
            let steps = case["steps"].as_array().expect("a list of steps");
            let got = play(steps);
            replay.check(
                &format!("{section}: {}", word(case, "name")),
                &case["steps"],
                &got,
                &case["out"],
            );
            scripts += 1;
        }
    }
    assert_eq!(scripts, 150, "the recorder wrote another number of scripts");
    replay.finish("gap_page_c_language");
}
