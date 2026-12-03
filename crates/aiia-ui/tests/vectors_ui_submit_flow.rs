//! Replays what `tools/golden/js/ui_submit.mjs` recorded from the old page against the flow of
//! `aiia_ui::submit::Submit`.
//!
//! `aiia-ui-core` replays the rules on their own. This test drives the code that carries them out:
//! the Submit button and the answer of a countdown, with the routed `Http` double, the manual
//! scheduler and the recording seams. A recorded case gives the facts of the page and the answer
//! of the server, and the test compares everything that the old page did with what the flow did.

use std::rc::Rc;

use aiia_contract::vectors::{Replay, load};
use aiia_ui::app_ctx::{AppCtx, Handles};
use aiia_ui::seams::doubles::{
    FakeComposer, FakeImages, RecordingCounter, RecordingLive, RecordingStatus, RecordingTabs,
};
use aiia_ui::seams::{Args, Translate};
use aiia_ui::state::{ConnState, ImageItem, Task, TaskId, TaskLocal};
use aiia_ui::submit::doubles::FakeAnswerView;
use aiia_ui::submit::{Drawn, Submit};
use aiia_ui_core::countdown::{Answer, OptionBox};
use aiia_ui_core::lang::Lang;
use aiia_ui_web::http::FilePart;
use leptos::prelude::{Set, UpdateValue, WithValue};
use leptos::reactive::owner::Owner;
use serde_json::{Value, json};

/// The text that the recorder gave a key, so that a text from a key and a text from the server
/// cannot be mistaken for each other.
struct Marked(String);

impl Translate for Marked {
    fn lang(&self) -> Lang {
        Lang::DEFAULT
    }

    fn t(&self, key: &str, _args: Option<&Args>) -> String {
        format!("{}{key}", self.0)
    }
}

/// The page of a case, with every seam that the flow touches swapped for a record.
struct World {
    ctx: AppCtx,
    handles: Handles,
    view: Rc<FakeAnswerView>,
    status: Rc<RecordingStatus>,
    images: Rc<FakeImages>,
    counter: Rc<RecordingCounter>,
    live: Rc<RecordingLive>,
    tabs: Rc<RecordingTabs>,
    composer: Rc<FakeComposer>,
    submit: Rc<Submit>,
}

/// The list that the recorder gave the page: the answered task, a finished one, two waiting.
const TASKS: [(&str, &str); 4] = [
    ("t1", "active"),
    ("done", "completed"),
    ("b", "pending"),
    ("c", "pending"),
];

fn task_of(id: &str, status: &str) -> Task {
    serde_json::from_value(json!({ "task_id": id, "status": status })).expect("a task")
}

fn world(mark: &str, text: &str, active: Option<&str>) -> World {
    let (ctx, handles) = AppCtx::for_tests();
    let view = Rc::new(FakeAnswerView::with_text(text));
    let status = Rc::new(RecordingStatus::default());
    let images = Rc::new(FakeImages::default());
    let counter = Rc::new(RecordingCounter::default());
    let live = Rc::new(RecordingLive::default());
    let tabs = Rc::new(RecordingTabs::default());
    let composer = Rc::new(FakeComposer::default());
    let marked = Rc::new(Marked(mark.to_owned()));

    // The page holds one picture and a saved draft for the task that is answered.
    images
        .by_task
        .borrow_mut()
        .insert(TaskId::from("t1"), vec![ImageItem::default()]);
    images
        .files
        .borrow_mut()
        .push(Some(FilePart::Named("a.png".to_owned())));
    ctx.per_task.update_value(|records| {
        records.insert(
            TaskId::from("t1"),
            TaskLocal {
                text: Some("saved".to_owned()),
                options_state: Some(vec![true]),
                images: vec![ImageItem::default()],
                ..TaskLocal::default()
            },
        );
    });
    ctx.active.set(active.map(TaskId::from));
    ctx.update_seams(|seams| {
        seams.status = status.clone();
        seams.translate = marked;
        seams.images = images.clone();
        seams.counter = counter.clone();
        seams.live = live.clone();
        seams.tabs = tabs.clone();
        seams.composer = composer.clone();
    });
    let submit = Submit::new(ctx, view.clone());
    World {
        ctx,
        handles,
        view,
        status,
        images,
        counter,
        live,
        tabs,
        composer,
        submit,
    }
}

impl World {
    fn shown(&self) -> Value {
        self.status
            .messages
            .borrow()
            .iter()
            .map(|(text, kind)| json!({ "text": text, "kind": kind.as_str() }))
            .collect()
    }

    fn saved_cleared(&self) -> bool {
        self.ctx.per_task.with_value(|records| {
            records.get(&TaskId::from("t1")).is_none_or(|record| {
                record.text.is_none() && record.options_state.is_none() && record.images.is_empty()
            })
        })
    }

    /// The tasks that the page switched to: the calls `switch` of the `Tabs` seam.
    fn switched(&self) -> Vec<String> {
        self.tabs
            .calls
            .all()
            .iter()
            .filter_map(|call| call.strip_prefix("switch "))
            .map(str::to_owned)
            .collect()
    }

    /// How many times the page asked for the focus of the answer box: the calls `request_focus`
    /// of the `ComposerPort` seam.
    fn focus(&self) -> usize {
        self.composer
            .calls
            .all()
            .iter()
            .filter(|call| *call == "request_focus")
            .count()
    }

    /// How many times the page read the task list: the calls `refresh` of the `Live` seam.
    fn refreshes(&self) -> usize {
        self.live
            .calls
            .all()
            .iter()
            .filter(|call| *call == "refresh")
            .count()
    }

    fn countdown_cleared(&self) -> bool {
        self.live
            .calls
            .all()
            .contains(&"clear_countdown t1".to_owned())
    }
}

fn in_owner(work: impl FnOnce()) {
    let owner = Owner::new();
    owner.with(work);
    owner.cleanup();
}

fn button_case(vectors: &Value, case: &Value) -> Value {
    let mark = vectors["key_mark"].as_str().expect("the mark of a key");
    let status = u16::try_from(case["status"].as_u64().expect("a status")).expect("a status");
    let body = case["body"].as_str().expect("a body");
    let active = case["active"].as_str();
    let switched = case["switched"] == json!(true);
    let url = match active {
        Some(id) => format!("/api/tasks/{id}/submit"),
        None => "/api/submit".to_owned(),
    };

    let mut observed = Value::Null;
    in_owner(|| {
        let page = world(mark, "answer", active);
        page.view.drawn.replace(Some(Drawn {
            rendered_for: None,
            boxes: vec![OptionBox {
                label: "Yes".to_owned(),
                checked: true,
                recommended: false,
            }],
        }));
        page.handles.http.answer(&url, status, body);
        if switched {
            page.handles.http.hold(&url);
        }
        page.submit.press();
        page.handles.settle();
        if switched {
            page.ctx.active.set(Some(TaskId::from("other")));
            page.handles.http.release(&url);
            page.handles.settle();
        }
        observed = json!({
            "shown": page.shown(),
            "textarea_cleared": page.view.cleared.get() > 0,
            "counter_refreshed": page.counter.refreshed.get() > 0,
            "options_unchecked": page.view.unticked.get() > 0,
            "images_cleared": page.images.cleared.get() > 0,
            "saved_cleared": page.saved_cleared(),
            "refreshed": page.refreshes(),
            "button_enabled": !page.view.disabled.get(),
        });
    });
    observed
}

#[test]
fn the_button_flow_does_what_the_old_page_did() {
    let vectors = load("ui_submit").expect("the vectors are recorded");
    let cases = vectors["button_reply"].as_array().expect("the cases");
    assert!(cases.len() >= 900, "the recording is not a stub");
    let mut replay = Replay::new();
    for (index, case) in cases.iter().enumerate() {
        let want = &case["want"];
        replay.check(
            &format!("button flow, case {index}"),
            &json!({
                "status": case["status"],
                "body": case["body"],
                "active": case["active"],
                "switched": case["switched"],
            }),
            &button_case(&vectors, case),
            &json!({
                "shown": want["shown"],
                "textarea_cleared": want["textarea_cleared"],
                "counter_refreshed": want["counter_refreshed"],
                "options_unchecked": want["options_unchecked"],
                "images_cleared": want["images_cleared"],
                "saved_cleared": want["saved_cleared"],
                "refreshed": want["refreshed"],
                "button_enabled": want["button_enabled"],
            }),
        );
    }
    replay.finish("ui_submit button flow");
}

fn task_case(vectors: &Value, case: &Value) -> Value {
    let mark = vectors["key_mark"].as_str().expect("the mark of a key");
    let status = u16::try_from(case["status"].as_u64().expect("a status")).expect("a status");
    let body = case["body"].as_str().expect("a body");
    let active = case["active"].as_str();
    let only_prompt = case["onlyPrompt"] == json!(true);
    let stream = case["sse"] == json!(true);

    let mut observed = Value::Null;
    in_owner(|| {
        let page = world(mark, "typed", active);
        page.ctx.conn.set(if stream {
            ConnState::Connected
        } else {
            ConnState::Disconnected
        });
        page.ctx.tasks.set(
            TASKS
                .iter()
                .map(|(id, status)| task_of(id, status))
                .collect(),
        );
        page.handles
            .http
            .answer("/api/tasks/t1/submit", status, body);

        let submit = Rc::clone(&page.submit);
        let answer = Answer {
            text: "typed".to_owned(),
            options: Vec::new(),
            images: 0,
            only_prompt,
        };
        page.ctx.spawner().spawn(Box::pin(async move {
            submit
                .submit_task_feedback(&TaskId::from("t1"), &answer, Vec::new())
                .await;
        }));
        page.handles.settle();

        let refreshed_now = page.refreshes();
        // The recorder keeps the delay of each timer. The manual scheduler says how many are
        // waiting, and a timer that falls due at 200 ms and not before shows its delay.
        let mut timers = Vec::new();
        if page.handles.scheduler.pending() > 0 {
            page.handles.advance(199);
            assert!(
                page.handles.scheduler.pending() > 0,
                "a timer fired before 200 ms"
            );
            page.handles.advance(1);
            assert_eq!(page.handles.scheduler.pending(), 0, "one timer at 200 ms");
            timers.push(200);
        }
        observed = json!({
            "shown": page.shown(),
            "focus": page.focus(),
            "countdown_cleared": page.countdown_cleared(),
            "saved_cleared": page.saved_cleared(),
            "textarea_cleared": page.view.cleared.get() > 0,
            "images_cleared": page.images.cleared.get() > 0,
            "refreshed_now": refreshed_now,
            "timers": timers,
            "refreshed_after_timers": page.refreshes(),
            "switched": page.switched(),
        });
    });
    observed
}

#[test]
fn the_flow_of_a_countdown_answer_does_what_the_old_page_did() {
    let vectors = load("ui_submit").expect("the vectors are recorded");
    let cases = vectors["task_reply"].as_array().expect("the cases");
    assert!(cases.len() >= 1400, "the recording is not a stub");
    let mut replay = Replay::new();
    for (index, case) in cases.iter().enumerate() {
        let want = &case["want"];
        replay.check(
            &format!("task flow, case {index}"),
            &json!({
                "status": case["status"],
                "body": case["body"],
                "active": case["active"],
                "onlyPrompt": case["onlyPrompt"],
                "sse": case["sse"],
            }),
            &task_case(&vectors, case),
            &json!({
                "shown": want["shown"],
                "focus": want["focus"],
                "countdown_cleared": want["countdown_cleared"],
                "saved_cleared": want["saved_cleared"],
                "textarea_cleared": want["textarea_cleared"],
                "images_cleared": want["images_cleared"],
                "refreshed_now": want["refreshed_now"],
                "timers": want["timers"],
                "refreshed_after_timers": want["refreshed_after_timers"],
                "switched": want["switched"],
            }),
        );
    }
    replay.finish("ui_submit task flow");
}

/// The typing extension is the driver's request, `net::post_typing_extend` of S2. The recording of
/// the old page holds what it sent for each kind of task id, so this keeps S2's function to the
/// same URL, method, header and body. The first worker of this slice had a copy of the request,
/// and this test is what is left of its replay.
#[test]
fn typing_asks_for_a_minute_through_the_request_of_s2() {
    use aiia_ui::tasks_sync::net::post_typing_extend;
    use aiia_ui_web::http::{Body, Method};
    use futures_util::FutureExt;

    let vectors = load("ui_submit").expect("the vectors are recorded");
    let cases = vectors["extend"].as_array().expect("a group of cases");
    assert!(cases.len() >= 3, "the recording is not a stub");
    let mut replay = Replay::new();
    for (index, case) in cases.iter().enumerate() {
        let task_id = case["task_id"].as_str().expect("a task id");
        let (_ctx, handles) = AppCtx::for_tests();
        let (ok, _) = post_typing_extend(&*handles.http, task_id)
            .now_or_never()
            .expect("the double answers at once");
        assert!(!ok, "no route was set, so the double refuses");
        let requests = handles.http.requests();
        assert_eq!(requests.len(), 1, "case {index}");
        let request = &requests[0];
        let body = match &request.body {
            Body::Json(text) => text.clone(),
            other => panic!("a JSON body is expected: {other:?}"),
        };
        // `WebHttp::send` writes `application/json` for a JSON body when the request names no
        // type, so that is the header that the server sees.
        let content_type = request
            .header("content-type")
            .unwrap_or("application/json")
            .to_owned();
        let got = json!({
            "url": request.url,
            "method": if request.method == Method::Post { "POST" } else { "other" },
            "headers": { "Content-Type": content_type },
            "body": body,
        });
        replay.check(&format!("extend, case {index}"), case, &got, &case["want"]);
    }
    replay.finish("ui_submit extend");
}
