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
    FakeAnswerImages, FakeImages, RecordingBoard, RecordingCharCounter, RecordingStatus,
    RecordingTaskList, RecordingTaskSwitcher,
};
use aiia_ui::seams::{Args, Translate};
use aiia_ui::state::{ConnState, ImageItem, Task, TaskId, TaskLocal};
use aiia_ui::submit::doubles::FakeAnswerView;
use aiia_ui::submit::{Drawn, Submit};
use aiia_ui_core::board::Input;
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
    counter: Rc<RecordingCharCounter>,
    list: Rc<RecordingTaskList>,
    switcher: Rc<RecordingTaskSwitcher>,
    board: Rc<RecordingBoard>,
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
    let answer_images = Rc::new(FakeAnswerImages::default());
    let counter = Rc::new(RecordingCharCounter::default());
    let list = Rc::new(RecordingTaskList::default());
    let switcher = Rc::new(RecordingTaskSwitcher::default());
    let board = Rc::new(RecordingBoard::default());
    let marked = Rc::new(Marked(mark.to_owned()));

    // The page holds one picture and a saved draft for the task that is answered.
    images
        .by_task
        .borrow_mut()
        .insert(TaskId::from("t1"), vec![ImageItem::default()]);
    answer_images
        .composer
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
        seams.answer_images = answer_images;
        seams.char_counter = counter.clone();
        seams.task_list = list.clone();
        seams.task_switcher = switcher.clone();
        seams.board = board.clone();
    });
    let submit = Submit::new(ctx, view.clone());
    World {
        ctx,
        handles,
        view,
        status,
        images,
        counter,
        list,
        switcher,
        board,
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

    fn switched(&self) -> Vec<String> {
        self.switcher
            .calls
            .all()
            .iter()
            .filter_map(|call| call.strip_prefix("switch_to "))
            .map(str::to_owned)
            .collect()
    }

    fn focus(&self) -> usize {
        self.switcher
            .calls
            .all()
            .iter()
            .filter(|call| *call == "request_input_focus")
            .count()
    }

    fn countdown_cleared(&self) -> bool {
        self.board
            .inputs
            .borrow()
            .iter()
            .any(|input| matches!(input, Input::ClearCountdown { task_id } if task_id == "t1"))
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
            "counter_refreshed": !page.counter.calls.is_empty(),
            "options_unchecked": page.view.unticked.get() > 0,
            "images_cleared": page.images.cleared.get() > 0,
            "saved_cleared": page.saved_cleared(),
            "refreshed": page.list.calls.len(),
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

        let refreshed_now = page.list.calls.len();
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
            "refreshed_after_timers": page.list.calls.len(),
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
