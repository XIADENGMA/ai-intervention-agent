//! The countdown of the page against the real task board, in virtual time.
//!
//! The board is the one of `aiia-ui-core`. The driver of S2 runs it on the page, and it also runs
//! the poll, the health check and the stream, whose timers would hide the exact ticks that these
//! rows count. So a board-only harness plays the part of the driver for the board effects: it
//! carries out the timers, answers the list reads from a model of the server, and gives `Draw`,
//! `AutoSubmit` and `ServiceAnswered` to the hooks in `HookHub`, as the driver does. The typing
//! extension goes out through `net::post_typing_extend` of S2, and the prompts through
//! `net::read_prompts`. The driver itself is tested by S2, and with this page in a browser by
//! `tools/browser/s4_submit.mjs`.
//!
//! Time moves only when a test says so, so a countdown of a minute runs in a blink and the
//! gaps of 6 s, 10 s and 30 s are exact. The rows are C-01 to C-11 and A-13 of the parity list.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use aiia_types::{Task, TaskStatus, TasksResponse};
use aiia_ui::app_ctx::AppCtx;
use aiia_ui::closed_card::ClosedCard;
use aiia_ui::closed_card::doubles::FakeCardView;
use aiia_ui::countdown_ui::CountdownUi;
use aiia_ui::countdown_ui::doubles::FakeCountdownView;
use aiia_ui::seams::doubles::RecordingLive;
use aiia_ui::seams::{Live, LocalFuture, SharedMode};
use aiia_ui::state::TaskId;
use aiia_ui::submit::doubles::{Page, form_of, in_owner};
use aiia_ui::tasks_sync::net;
use aiia_ui_core::board::{
    Board, BoardConfig, Effect, Input, PageFacts, ReadResult, StorageFacts, Timer,
};
use aiia_ui_core::live::ReadReason;
use aiia_ui_core::task_diff::Countdown as CountdownState;
use aiia_ui_web::http::{Body, HttpError};
use aiia_ui_web::timers::TimerToken;
use leptos::prelude::Set;

/// One task of the model of the server. The deadline is in the server's seconds, and the server's
/// clock reads the same as the page's.
struct ServerTask {
    id: &'static str,
    timeout: i64,
    deadline: f64,
}

impl ServerTask {
    fn as_task(&self, now_s: f64, first: bool) -> Task {
        let counts = self.timeout > 0;
        Task {
            task_id: self.id.to_owned(),
            status: if first {
                TaskStatus::Active
            } else {
                TaskStatus::Pending
            },
            prompt: format!("prompt of {}", self.id),
            auto_resubmit_timeout: Some(self.timeout),
            remaining_time: Some(if counts {
                ((self.deadline - now_s).floor() as i64).max(0)
            } else {
                0
            }),
            deadline: counts.then_some(self.deadline),
            ..Task::default()
        }
    }
}

/// The part of the driver of S2 that runs the board: the timers, the list reads and the effects.
struct LocalBoard {
    ctx: AppCtx,
    board: RefCell<Board>,
    timers: RefCell<Vec<(Timer, TimerToken)>>,
    server: Vec<ServerTask>,
    me: Weak<LocalBoard>,
}

impl LocalBoard {
    fn new(ctx: AppCtx, server: Vec<ServerTask>) -> Rc<Self> {
        Rc::new_cyclic(|me| Self {
            ctx,
            board: RefCell::new(Board::new(BoardConfig::default())),
            timers: RefCell::new(Vec::new()),
            server,
            me: me.clone(),
        })
    }

    /// The server refused more typing extensions for the task (`__aiiaTypingAutoExtendBlocked`).
    fn extend_blocked(&self, id: &TaskId) -> bool {
        self.board
            .borrow()
            .state()
            .countdown
            .extend_blocked
            .contains_key(id.as_str())
    }

    /// `Extend`: the request goes out through the function of S2, and the answer goes back to the
    /// board, which decides whether the task is blocked and moves the deadline.
    fn extend(&self, task_id: String) {
        let me = self.me.clone();
        let http = self.ctx.http();
        self.ctx.spawner().spawn(Box::pin(async move {
            let (ok, body) = net::post_typing_extend(http.as_ref(), &task_id).await;
            if let Some(me) = me.upgrade() {
                me.dispatch(Input::ExtendAnswered { task_id, ok, body });
            }
        }));
    }

    fn dispatch(&self, input: Input) {
        let now = self.ctx.clock().now_ms() as i64;
        let effects = self.board.borrow_mut().handle(now, input);
        let active = self.board.borrow().active_task_id().map(TaskId::from);
        self.ctx.active.set(active);
        for effect in effects {
            self.carry_out(&effect);
        }
    }

    fn carry_out(&self, effect: &Effect) {
        match effect {
            Effect::SetTimer {
                timer,
                delay_ms,
                repeat,
            } => {
                let timer = *timer;
                let me = self.me.clone();
                let fire = move || {
                    if let Some(me) = me.upgrade() {
                        me.dispatch(Input::Timer { timer });
                    }
                };
                let scheduler = self.ctx.scheduler();
                let token = if *repeat {
                    scheduler.every(*delay_ms, Box::new(fire))
                } else {
                    scheduler.after(*delay_ms, Box::new(fire))
                };
                self.timers.borrow_mut().push((timer, token));
            }
            Effect::ClearTimer { timer } => {
                self.timers.borrow_mut().retain(|(have, _)| have != timer);
            }
            Effect::FetchTasks { ticket } => {
                let result = self.answer_read();
                self.dispatch(Input::ReadAnswered {
                    ticket: *ticket,
                    result,
                });
            }
            Effect::Draw {
                task_id,
                remaining,
                offset,
            } => {
                let id = TaskId::from(task_id.as_str());
                let hooks = self.ctx.seams().hooks;
                hooks.each(|hook| hook.draw(&id, *remaining, *offset));
            }
            Effect::AutoSubmit { task_id } => {
                let id = TaskId::from(task_id.as_str());
                let hooks = self.ctx.seams().hooks;
                hooks.each(|hook| hook.auto_submit(&id));
            }
            Effect::ServiceAnswered => {
                let hooks = self.ctx.seams().hooks;
                hooks.each(|hook| hook.service_answered());
            }
            Effect::Extend { task_id } => self.extend(task_id.clone()),
            // The other effects belong to slices that this test does not run.
            _ => {}
        }
    }

    fn answer_read(&self) -> ReadResult {
        let now_s = self.ctx.clock().now_ms() / 1000.0;
        let tasks = self
            .server
            .iter()
            .enumerate()
            .map(|(index, task)| task.as_task(now_s, index == 0))
            .collect();
        ReadResult::Body {
            body: TasksResponse {
                success: true,
                tasks: Some(tasks),
                stats: None,
                server_time: Some(now_s),
                error: None,
            },
            page: PageFacts::default(),
            storage: StorageFacts::default(),
        }
    }
}

/// The `Live` seam of the harness. The calls that the page makes into S2 and that matter here
/// reach the board or the network. The rest is recorded and does nothing.
struct HarnessLive {
    local: Weak<LocalBoard>,
    ctx: AppCtx,
    record: RecordingLive,
}

impl Live for HarnessLive {
    fn refresh(&self) -> LocalFuture<()> {
        self.record.refresh()
    }

    fn read(&self, reason: ReadReason) {
        self.record.read(reason);
    }

    fn load_details(&self, id: &TaskId) -> LocalFuture<()> {
        self.record.load_details(id)
    }

    fn typed(&self) {
        if let Some(local) = self.local.upgrade() {
            local.dispatch(Input::Typed);
        }
    }

    fn switch_began(&self, id: &TaskId) {
        self.record.switch_began(id);
    }

    fn switch_settled(&self) {
        self.record.switch_settled();
    }

    fn clear_countdown(&self, id: &TaskId) {
        self.record.clear_countdown(id);
        if let Some(local) = self.local.upgrade() {
            local.dispatch(Input::ClearCountdown {
                task_id: id.to_string(),
            });
        }
    }

    fn suppress_config_echo(&self, ms: Option<f64>) {
        self.record.suppress_config_echo(ms);
    }

    fn countdown(&self, id: &TaskId) -> Option<CountdownState> {
        self.record.countdown(id)
    }

    fn is_switching(&self) -> bool {
        self.record.is_switching()
    }

    fn sse_connected(&self) -> bool {
        self.record.sse_connected()
    }

    fn shared_mode(&self) -> SharedMode {
        self.record.shared_mode()
    }

    fn refresh_page(&self) {
        self.record.refresh_page();
    }

    fn show_no_content_page(&self) {
        self.record.show_no_content_page();
    }

    /// What the driver does with the answer of the prompts: a good one replaces the prompts of the
    /// page, and any other leaves them (`fetchFeedbackPromptsFresh`).
    fn fetch_prompts(&self) -> LocalFuture<()> {
        let http = self.ctx.http();
        let ctx = self.ctx;
        Box::pin(async move {
            if let Some(answer) = net::read_prompts(http.as_ref()).await
                && answer.status == "success"
                && let Some(config) = answer.config
            {
                ctx.prompts.set(config);
            }
        })
    }
}

struct World {
    page: Page,
    ring: Rc<FakeCountdownView>,
    card_view: Rc<FakeCardView>,
    card: Rc<ClosedCard>,
    local: Rc<LocalBoard>,
    elapsed_ms: u32,
    _countdown: Rc<CountdownUi>,
}

/// A page with the tasks `(id, seconds)`. The first one is the task on screen. The answers that
/// every scenario needs are set; a test overrides what it cares about.
fn world(tasks: &[(&'static str, i64)]) -> World {
    let page = Page::new();
    let now_s = page.ctx.clock().now_ms() / 1000.0;
    let ids: Vec<&str> = tasks.iter().map(|(id, _)| *id).collect();
    let ring = Rc::new(FakeCountdownView::with_rings(&ids));
    let card_view = Rc::new(FakeCardView::default());
    let card = ClosedCard::new(page.ctx, card_view.clone());
    let countdown = CountdownUi::new(page.ctx, ring.clone(), page.answer.clone(), page.submit());
    let server = tasks
        .iter()
        .map(|(id, timeout)| ServerTask {
            id,
            timeout: *timeout,
            deadline: now_s + *timeout as f64,
        })
        .collect();
    let local = LocalBoard::new(page.ctx, server);
    let live = HarnessLive {
        local: Rc::downgrade(&local),
        ctx: page.ctx,
        record: RecordingLive::default(),
    };
    page.ctx.update_seams(|seams| seams.live = Rc::new(live));
    let hooks = page.ctx.seams().hooks;
    hooks.add(countdown.clone());
    hooks.add(card.clone());
    for (id, _) in tasks {
        page.handles.http.answer(
            &format!("/api/tasks/{id}/submit"),
            200,
            r#"{"success":true}"#,
        );
    }
    World {
        page,
        ring,
        card_view,
        card,
        local,
        elapsed_ms: 0,
        _countdown: countdown,
    }
}

fn prompts_body(prompt: &str) -> String {
    serde_json::json!({
        "status": "success",
        "config": { "resubmit_prompt": prompt },
    })
    .to_string()
}

impl World {
    fn read(&self) {
        self.local.dispatch(Input::ReadTasks {
            reason: ReadReason::Manual,
        });
        self.page.handles.settle();
    }

    /// Let `ms` pass in steps of ten, so that every timer sees the clock at its own due time.
    fn pass(&mut self, ms: u32) {
        assert_eq!(ms % 10, 0, "time moves in steps of 10 ms");
        for _ in 0..ms / 10 {
            self.page.handles.clock.advance(10.0);
            self.page.handles.scheduler.advance(10);
            self.page.handles.settle();
            self.elapsed_ms += 10;
        }
    }

    /// Somebody types: the box holds the text and the board hears of the key.
    fn type_text(&self, text: &str) {
        self.page.answer.text.replace(Some(text.to_owned()));
        self.local.dispatch(Input::Typed);
    }

    fn answer(&self, url: &str, status: u16, body: &str) {
        self.page.handles.http.answer(url, status, body);
    }

    fn numbers(&self, id: &str) -> Vec<String> {
        self.ring
            .drawn
            .borrow()
            .iter()
            .filter(|drawn| drawn.task_id == id)
            .map(|drawn| drawn.number.clone())
            .collect()
    }

    fn count(&self, url: &str) -> usize {
        self.page.handles.http.count(url)
    }

    fn submits(&self, id: &str) -> Vec<Vec<(String, String)>> {
        let url = format!("/api/tasks/{id}/submit");
        self.page
            .handles
            .http
            .requests()
            .iter()
            .filter(|request| request.url == url)
            .map(form_of)
            .collect()
    }

    /// The seconds, as the clock stood at the end of a step, at which `count` of `url` grew.
    fn growth_of(&self, url: &str, seen: &mut usize, marks: &mut Vec<u32>) {
        let now = self.count(url);
        if now > *seen {
            *seen = now;
            marks.push(self.elapsed_ms);
        }
    }
}

fn pair(name: &str, value: &str) -> (String, String) {
    (name.to_owned(), value.to_owned())
}

const PROMPTS_URL: &str = "/api/get-feedback-prompts";
const EXTEND_T1: &str = "/api/tasks/t1/extend";
const SUBMIT_T1: &str = "/api/tasks/t1/submit";

#[test]
fn the_ring_drains_a_second_at_a_time_and_stops_with_the_countdown() {
    in_owner(|| {
        let mut world = world(&[("t1", 5)]);
        world.answer(PROMPTS_URL, 200, &prompts_body(""));
        world.read();
        assert_eq!(world.page.handles.scheduler.pending(), 1, "the ticker runs");
        world.pass(5_000);

        assert_eq!(world.numbers("t1"), ["4", "3", "2", "1", "0"]);
        let offsets: Vec<f64> = world
            .ring
            .drawn
            .borrow()
            .iter()
            .filter_map(|drawn| drawn.offset.parse().ok())
            .collect();
        assert!(offsets.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(
            world.ring.drawn.borrow()[4].offset,
            "56.548667764616276",
            "an empty ring is a full circumference of offset"
        );
        assert_eq!(
            world.page.handles.scheduler.pending(),
            0,
            "the ticker stops when no countdown runs"
        );
        world.pass(10_000);
        assert_eq!(world.numbers("t1").len(), 5);
    });
}

#[test]
fn a_task_without_a_countdown_has_no_ring_and_sends_nothing() {
    in_owner(|| {
        let mut world = world(&[("t1", 0)]);
        world.read();
        world.pass(20_000);
        assert!(world.ring.drawn.borrow().is_empty());
        assert_eq!(world.page.handles.scheduler.pending(), 0);
        assert!(world.page.handles.http.requests().is_empty());
    });
}

#[test]
fn a_hidden_page_draws_nothing_and_draws_the_right_number_on_return() {
    in_owner(|| {
        let mut world = world(&[("t1", 60)]);
        world.read();
        world.pass(3_000);
        assert_eq!(world.numbers("t1"), ["59", "58", "57"]);

        world.local.dispatch(Input::Visibility { hidden: true });
        world.pass(20_000);
        assert_eq!(world.numbers("t1").len(), 3, "no write while hidden");

        world.local.dispatch(Input::Visibility { hidden: false });
        assert_eq!(world.numbers("t1").len(), 4, "one redraw on return");
        assert_eq!(world.numbers("t1")[3], "37");
        world.pass(1_000);
        assert_eq!(world.numbers("t1")[4], "36");
    });
}

#[test]
fn a_countdown_that_ends_while_the_page_is_hidden_still_answers() {
    in_owner(|| {
        let mut world = world(&[("t1", 5)]);
        world.answer(PROMPTS_URL, 200, &prompts_body("keep going"));
        world.read();
        world.pass(1_000);
        world.local.dispatch(Input::Visibility { hidden: true });
        world.pass(5_000);
        assert_eq!(world.numbers("t1"), ["4"]);
        assert_eq!(
            world.submits("t1"),
            [vec![
                pair("feedback_text", "keep going"),
                pair("selected_options", "[]"),
                pair("auto_resubmit", "1"),
            ]]
        );
    });
}

#[test]
fn an_empty_box_sends_the_resubmit_prompt_once_and_marks_it() {
    in_owner(|| {
        let mut world = world(&[("t1", 3)]);
        world.answer(PROMPTS_URL, 200, &prompts_body("keep going"));
        world.read();
        world.pass(2_990);
        assert!(world.submits("t1").is_empty());
        world.pass(10);
        assert_eq!(
            world.submits("t1"),
            [vec![
                pair("feedback_text", "keep going"),
                pair("selected_options", "[]"),
                pair("auto_resubmit", "1"),
            ]]
        );
        world.pass(120_000);
        assert_eq!(world.count(SUBMIT_T1), 1, "an accepted answer ends it");
        assert_eq!(world.count(PROMPTS_URL), 1);
        assert_eq!(world.numbers("t1"), ["2", "1", "0"]);
    });
}

#[test]
fn an_empty_box_without_a_prompt_sends_nothing() {
    in_owner(|| {
        let mut world = world(&[("t1", 3)]);
        world.answer(PROMPTS_URL, 200, &prompts_body(""));
        world.read();
        world.pass(10_000);
        assert_eq!(world.count(SUBMIT_T1), 0);
        assert_eq!(world.count(PROMPTS_URL), 1);
    });
}

#[test]
fn text_typed_near_the_end_asks_for_one_extension_at_once_and_goes_out_later_as_typed() {
    in_owner(|| {
        let mut world = world(&[("t1", 20)]);
        world.answer(
            EXTEND_T1,
            200,
            r#"{"success":true,"new_remaining_time":69,"new_auto_resubmit_timeout":80}"#,
        );
        world.read();
        world.pass(10_500);
        assert_eq!(world.count(EXTEND_T1), 0, "nobody types yet");
        world.type_text("typed words");
        world.pass(490);
        assert_eq!(world.count(EXTEND_T1), 0, "the next tick asks, not the key");
        world.pass(10);

        assert_eq!(world.count(EXTEND_T1), 1);
        let requests = world.page.handles.http.requests();
        assert_eq!(requests[0].url, EXTEND_T1);
        assert!(matches!(
            &requests[0].body,
            Body::Json(text) if text == r#"{"seconds":60,"reason":"typing"}"#
        ));

        world.pass(1_000);
        assert_eq!(
            world.numbers("t1").last().map(String::as_str),
            Some("68"),
            "the ring counts on from the new time"
        );
        assert!(world.submits("t1").is_empty());

        world.pass(68_000);
        assert_eq!(world.count(EXTEND_T1), 1, "an idle box asks no more");
        assert_eq!(
            world.submits("t1"),
            [vec![
                pair("feedback_text", "typed words"),
                pair("selected_options", "[]"),
            ]],
            "typed text is an answer, so the answer is not marked"
        );
        assert_eq!(world.elapsed_ms, 80_000);
    });
}

#[test]
fn extensions_are_six_seconds_apart_and_ten_idle_seconds_end_the_hold() {
    in_owner(|| {
        let mut world = world(&[("t1", 20)]);
        world.page.handles.http.fail(
            EXTEND_T1,
            HttpError::Network {
                url: EXTEND_T1.to_owned(),
                reason: "down".to_owned(),
            },
        );
        world.read();
        let (mut asked, mut sent) = (0, Vec::new());
        let (mut answered, mut answers) = (0, Vec::new());
        for tenth in 0..250 {
            if [45, 65, 85, 105].contains(&tenth) {
                world.type_text("still typing");
            }
            world.pass(100);
            world.growth_of(EXTEND_T1, &mut asked, &mut sent);
            world.growth_of(SUBMIT_T1, &mut answered, &mut answers);
        }
        assert_eq!(sent, [5_000, 11_000, 17_000]);
        assert_eq!(
            answers,
            [21_000],
            "at zero the hold lasts until the last key is ten seconds old"
        );
        assert_eq!(
            world.submits("t1"),
            [vec![
                pair("feedback_text", "still typing"),
                pair("selected_options", "[]"),
            ]]
        );
    });
}

#[test]
fn once_the_server_refuses_the_limit_typed_text_goes_out_at_zero() {
    in_owner(|| {
        let mut world = world(&[("t1", 20)]);
        world.answer(
            EXTEND_T1,
            422,
            r#"{"success":false,"code":"extends_limit_reached","error":"limit"}"#,
        );
        world.read();
        let (mut asked, mut sent) = (0, Vec::new());
        let (mut answered, mut answers) = (0, Vec::new());
        for tenth in 0..300 {
            if tenth % 20 == 5 && tenth < 250 {
                world.type_text("last words");
            }
            world.pass(100);
            world.growth_of(EXTEND_T1, &mut asked, &mut sent);
            world.growth_of(SUBMIT_T1, &mut answered, &mut answers);
        }
        assert_eq!(sent, [5_000], "the block is for good");
        assert_eq!(answers, [20_000], "typing no longer holds the task");
        assert_eq!(
            world.submits("t1"),
            [vec![
                pair("feedback_text", "last words"),
                pair("selected_options", "[]"),
            ]]
        );
        assert!(
            world.local.extend_blocked(&TaskId::from("t1")),
            "the board remembers the refusal"
        );
    });
}

#[test]
fn typing_in_one_task_does_not_extend_another() {
    in_owner(|| {
        let mut world = world(&[("a", 20), ("b", 12)]);
        world.answer(
            "/api/tasks/a/extend",
            200,
            r#"{"success":true,"new_remaining_time":75,"new_auto_resubmit_timeout":80}"#,
        );
        world.answer(PROMPTS_URL, 200, &prompts_body("go"));
        world.read();
        world.pass(4_500);
        world.type_text("typed in a");
        world.pass(10_000);

        assert_eq!(world.count("/api/tasks/a/extend"), 1);
        assert_eq!(
            world.count("/api/tasks/b/extend"),
            0,
            "b was near its end too"
        );
        assert_eq!(
            world.submits("b"),
            [vec![
                pair("feedback_text", "go"),
                pair("selected_options", "[]"),
                pair("auto_resubmit", "1"),
            ]],
            "b ended on its own and the text of a stayed with a"
        );
        assert!(world.submits("a").is_empty());
    });
}

#[test]
fn a_task_in_the_background_ends_with_what_the_page_saved_for_it() {
    in_owner(|| {
        let mut world = world(&[("a", 30), ("b", 4)]);
        world
            .page
            .ctx
            .with_task_local(&TaskId::from("b"), |record| {
                record.text = Some("saved for b".to_owned());
            });
        world
            .page
            .answer
            .text
            .replace(Some("in the box of a".to_owned()));
        world.read();
        world.pass(4_000);
        assert_eq!(
            world.submits("b"),
            [vec![
                pair("feedback_text", "saved for b"),
                pair("selected_options", "[]"),
            ]]
        );
        assert_eq!(world.count(PROMPTS_URL), 0);
        assert!(
            world.page.said().is_empty(),
            "nothing is said for a task off screen"
        );
    });
}

#[test]
fn a_failed_answer_is_tried_again_by_the_list_but_once_in_thirty_seconds() {
    in_owner(|| {
        let mut world = world(&[("t1", 3)]);
        world.answer(PROMPTS_URL, 200, &prompts_body("keep going"));
        world.answer(SUBMIT_T1, 500, r#"{"success":false,"error":"down"}"#);
        world.read();
        let (mut answered, mut answers) = (0, Vec::new());
        for second in 0..70 {
            if second % 2 == 1 {
                world.read();
            }
            world.pass(1_000);
            world.growth_of(SUBMIT_T1, &mut answered, &mut answers);
        }
        assert_eq!(answers, [3_000, 34_000, 64_000]);
    });
}

#[test]
fn the_closed_card_stays_five_seconds_and_goes_with_the_next_list_after_that() {
    in_owner(|| {
        let mut world = world(&[]);
        world.answer("/api/close", 200, r#"{"status":"success"}"#);
        world.card.press();
        world.page.handles.settle();
        assert!(world.card.is_up());
        assert!(world.card_view.shown.borrow().is_some());

        world.pass(1_000);
        world.read();
        assert!(world.card.is_up(), "a stopped instance may still answer");
        world.pass(3_980);
        world.read();
        assert!(world.card.is_up());
        world.pass(20);
        world.read();
        assert!(!world.card.is_up());
        assert_eq!(world.card_view.restored.borrow().len(), 1);
    });
}
