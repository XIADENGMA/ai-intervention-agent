//! Part B of `tests/test_new_task_notification_summary_r831.py`: which words go with the event
//! that announces a new task.
//!
//! The Python tests run `updateTasksList` of the old `multi_task.js` in Node, and read the events
//! that reach the notification manager. These tests run the Rust board that replaces it on the
//! same lists. A list is read as a `Task` of the wire, so a prompt that is no text cannot arrive:
//! the server writes a string, and the five cases of the Python file that feed `null`, a number,
//! an object, an array and `true` have no input here. The page in front, in the background and
//! with no task chosen are the three setups of the Python file (`FRONT`, `BACK`, `NO_ACTIVE`).
//!
//! The replay of the generated scenarios is `vectors_ui_board.rs`. This file keeps the exact
//! cases of the Python file, so that each of them has a lock of its own.

use aiia_types::{Task, TaskStatus, TasksResponse};
use aiia_ui_core::board::{
    Board, BoardConfig, Effect, Input, NEW_TASK_HINT_MS, PageFacts, ReadResult, StorageFacts, Timer,
};
use aiia_ui_core::live::ReadReason;

const QUESTION: &str = "请确认是否可以删除迁移文件？";

#[derive(Clone, Copy, Debug)]
enum Setup {
    Front,
    Back,
    Idle,
}

fn task(id: &str, prompt: &str) -> Task {
    Task {
        task_id: id.to_owned(),
        status: TaskStatus::Pending,
        prompt: prompt.to_owned(),
        auto_resubmit_timeout: Some(0),
        ..Task::default()
    }
}

struct Rig {
    board: Board,
    now: i64,
}

impl Rig {
    /// A page that has read `old` once. Without a task there is nothing chosen, which is the
    /// state of `NO_ACTIVE`.
    fn with(setup: Setup, old: Vec<Task>) -> Self {
        let mut rig = Rig {
            board: Board::new(BoardConfig {
                hidden: matches!(setup, Setup::Back),
                deep_link: String::new(),
            }),
            now: 0,
        };
        let first = rig.show(old);
        assert!(notes(&first).is_empty(), "the first list is no news");
        rig
    }

    /// The stream asks for a read, which a page in the background makes too.
    fn show(&mut self, tasks: Vec<Task>) -> Vec<Effect> {
        self.now += 1000;
        let started = self.board.handle(
            self.now,
            Input::ReadTasks {
                reason: ReadReason::Sse,
            },
        );
        let ticket = started
            .iter()
            .find_map(|effect| match effect {
                Effect::FetchTasks { ticket } => Some(*ticket),
                _ => None,
            })
            .expect("a read");
        self.board.handle(
            self.now,
            Input::ReadAnswered {
                ticket,
                result: ReadResult::Body {
                    body: TasksResponse {
                        success: true,
                        tasks: Some(tasks),
                        stats: None,
                        server_time: None,
                        error: None,
                    },
                    page: PageFacts::default(),
                    storage: StorageFacts::default(),
                },
            },
        )
    }

    /// The debounce of the pending count: the 150 ms timer ends.
    fn flush(&mut self) -> Vec<Effect> {
        self.now += i64::from(NEW_TASK_HINT_MS);
        self.board.handle(
            self.now,
            Input::Timer {
                timer: Timer::NewTaskHint,
            },
        )
    }
}

fn notes(effects: &[Effect]) -> Vec<(u32, String)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Notify { count, summary } => Some((*count, summary.clone())),
            _ => None,
        })
        .collect()
}

/// What the page tells the manager after it showed `list` on a page in the state `setup`.
fn announced_after(setup: Setup, old: Vec<Task>, list: Vec<Task>) -> Vec<(u32, String)> {
    let mut rig = Rig::with(setup, old);
    if matches!(setup, Setup::Front) {
        assert_eq!(rig.board.active_task_id(), Some("task-old"));
    }
    let shown = rig.show(list);
    let mut all = notes(&shown);
    all.extend(notes(&rig.flush()));
    all
}

fn old() -> Vec<Task> {
    vec![task("task-old", "an old question")]
}

fn with_new(prompt: &str) -> Vec<Task> {
    let mut list = old();
    list.push(task("task-new", prompt));
    list
}

fn setup_old(setup: Setup) -> Vec<Task> {
    if matches!(setup, Setup::Idle) {
        Vec::new()
    } else {
        old()
    }
}

fn setup_list(setup: Setup, prompt: &str) -> Vec<Task> {
    if matches!(setup, Setup::Idle) {
        vec![task("task-new", prompt)]
    } else {
        with_new(prompt)
    }
}

/// `TestOneNewRequestCarriesItsWords::test_the_event_has_the_first_words_of_the_new_request`
/// (front, back, idle).
#[test]
fn the_event_has_the_first_words_of_the_new_request() {
    for setup in [Setup::Front, Setup::Back, Setup::Idle] {
        let got = announced_after(setup, setup_old(setup), setup_list(setup, QUESTION));
        assert_eq!(got, [(1, QUESTION.to_owned())], "{setup:?}");
    }
}

/// `::test_it_is_the_new_request_and_not_an_old_one`.
#[test]
fn the_words_are_the_ones_of_the_new_request_and_not_an_old_one() {
    let first = vec![task("task-1", "first"), task("task-2", "second")];
    let mut list = first.clone();
    list.push(task("task-3", "third"));
    assert_eq!(
        announced_after(Setup::Back, first, list),
        [(1, "third".to_owned())]
    );
}

/// `::test_the_new_request_is_found_wherever_the_list_puts_it` (first, middle, last).
#[test]
fn the_new_request_is_found_wherever_the_list_puts_it() {
    for position in [0, 1, 2] {
        let before = vec![task("o1", "old one"), task("o2", "old two")];
        let mut list = before.clone();
        list.insert(position, task("task-new", QUESTION));
        assert_eq!(
            announced_after(Setup::Back, before, list),
            [(1, QUESTION.to_owned())],
            "position {position}"
        );
    }
}

/// `::test_the_task_list_prompt_is_given_as_the_server_sent_it` and
/// `::test_the_prompt_is_handed_over_untouched_so_its_length_says_if_it_was_cut`.
#[test]
fn the_prompt_goes_to_the_manager_as_the_server_sent_it() {
    let hundred = "p".repeat(100);
    let padded = format!("words{}", "\n".repeat(95));
    for prompt in [hundred, padded] {
        let got = announced_after(Setup::Back, Vec::new(), vec![task("task-new", &prompt)]);
        assert_eq!(got, [(1, prompt.clone())], "{} characters", prompt.len());
    }
}

/// `::test_a_request_with_no_usable_prompt_has_an_empty_summary` (the two cases that are text:
/// `''` and `'   '`) and `::test_a_task_without_a_prompt_field_is_an_empty_summary`.
#[test]
fn a_request_with_no_usable_prompt_has_an_empty_summary() {
    for prompt in ["", "   "] {
        let got = announced_after(Setup::Back, Vec::new(), vec![task("task-new", prompt)]);
        assert_eq!(got, [(1, String::new())], "{prompt:?}");
    }
    let missing: Task = serde_json::from_value(serde_json::json!({
        "task_id": "task-new", "status": "pending", "auto_resubmit_timeout": 0
    }))
    .expect("a task without a prompt");
    assert_eq!(missing.prompt, "");
    assert_eq!(
        announced_after(Setup::Back, Vec::new(), vec![missing]),
        [(1, String::new())]
    );
}

/// `TestSeveralNewRequestsAreCounted::test_two_in_one_update_have_no_summary` (front, back, idle).
#[test]
fn two_in_one_update_have_no_summary() {
    for setup in [Setup::Front, Setup::Back, Setup::Idle] {
        let mut list = setup_old(setup);
        list.push(task("a", "first words"));
        list.push(task("b", "second words"));
        let got = announced_after(setup, setup_old(setup), list);
        assert_eq!(got, [(2, String::new())], "{setup:?}");
    }
}

/// `::test_two_updates_inside_the_debounce_are_one_event_without_summary`.
#[test]
fn two_updates_inside_the_debounce_are_one_event_without_summary() {
    let mut rig = Rig::with(Setup::Front, old());
    let mut first = old();
    first.push(task("a", "first words"));
    let mut second = first.clone();
    second.push(task("b", "second words"));
    let mut all = notes(&rig.show(first));
    all.extend(notes(&rig.show(second)));
    all.extend(notes(&rig.flush()));
    assert_eq!(all, [(2, String::new())]);
}

/// `::test_the_next_request_after_a_flush_has_its_own_words`.
#[test]
fn the_next_request_after_a_flush_has_its_own_words() {
    let mut rig = Rig::with(Setup::Front, old());
    let mut first = old();
    first.push(task("a", "first words"));
    let mut second = first.clone();
    second.push(task("b", "second words"));
    let mut all = notes(&rig.show(first));
    all.extend(notes(&rig.flush()));
    all.extend(notes(&rig.show(second)));
    all.extend(notes(&rig.flush()));
    assert_eq!(
        all,
        [
            (1, "first words".to_owned()),
            (1, "second words".to_owned())
        ]
    );
}

/// `::test_words_of_a_pair_do_not_leak_into_a_later_single_request`.
#[test]
fn the_words_of_a_pair_do_not_leak_into_a_later_single_request() {
    let mut rig = Rig::with(Setup::Front, old());
    let mut pair = old();
    pair.push(task("a", "x one"));
    pair.push(task("b", "x two"));
    let mut third = pair.clone();
    third.push(task("c", "only c"));
    let mut all = notes(&rig.show(pair));
    all.extend(notes(&rig.flush()));
    all.extend(notes(&rig.show(third)));
    all.extend(notes(&rig.flush()));
    assert_eq!(all, [(2, String::new()), (1, "only c".to_owned())]);
}

/// `TestNothingNewIsNoEvent` (2 cases): the first list and a list that did not change.
#[test]
fn nothing_new_is_no_event() {
    let mut first = Rig {
        board: Board::new(BoardConfig {
            hidden: true,
            deep_link: String::new(),
        }),
        now: 0,
    };
    let mut all = notes(&first.show(vec![task("a", "first words")]));
    all.extend(notes(&first.flush()));
    assert!(all.is_empty());

    let mut same = Rig::with(Setup::Back, vec![task("a", "first words")]);
    let mut all = notes(&same.show(vec![task("a", "first words")]));
    all.extend(notes(&same.flush()));
    assert!(all.is_empty());
}
