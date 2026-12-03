//! The queue with the calls of the tests for the first answer and for the places in the queue.
//!
//! `tools/golden/vectors/rest1_queue.py` plays the calls of the Python tests on `TaskQueue`.
//! `tasks_support` plays the same script on the queue of the crate and compares what a caller
//! sees after each call: the value, the status changes, the tasks, the counts, the loop ledger
//! and the files. The threads below do what the vector cannot, and send answers at the same
//! moment.
//!
//! Locks the queue cases of `tests/test_first_answer_wins_r851.py`
//! (`TestTheQueueTakesOneAnswerPerTask` and `TestTheDecisionIsMadeUnderTheLock`) and of
//! `tests/test_answered_tasks_take_no_place_r1009.py` (`TestTheQueue`).

mod tasks_support;

use std::sync::{Arc, Barrier};
use std::thread;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::tasks::{CompleteError, NewTask, TaskQueue, TaskResult, TaskStatus};
use serde_json::json;

/// A round is cheap, and a decision that is taken outside the lock goes wrong in a few of them.
const ROUNDS: usize = 200;

#[test]
fn the_calls_of_the_python_tests_give_the_same_record() {
    tasks_support::replay_scenarios("rest1_queue");
}

fn answer(text: &str) -> TaskResult {
    let mut result = TaskResult::new();
    result.insert("user_input".to_owned(), json!(text));
    result.insert("selected_options".to_owned(), json!([]));
    result
}

fn queue_with_one_task() -> TaskQueue {
    let clock = Arc::new(ManualClock::new(1_767_225_600.25));
    let queue = TaskQueue::new(10, None, clock);
    let mut task = NewTask::new("t1", "prompt");
    task.auto_resubmit_timeout = 0;
    queue.add_task(task).expect("the queue takes the task");
    queue
}

/// Every answer is sent by its own thread. The threads start together, and each returns what the
/// queue said to its answer.
fn answer_together(queue: &TaskQueue, answers: &[TaskResult]) -> Vec<Result<(), CompleteError>> {
    let start = Barrier::new(answers.len());
    thread::scope(|scope| {
        let senders: Vec<_> = answers
            .iter()
            .map(|answer| {
                let start = &start;
                scope.spawn(move || {
                    start.wait();
                    queue.complete_task("t1", answer.clone())
                })
            })
            .collect();
        senders
            .into_iter()
            .map(|sender| sender.join().expect("the sender ran to its end"))
            .collect()
    })
}

/// `test_two_answers_that_arrive_together_one_is_taken` and the same with eight answers. The
/// queue says yes to one answer and `AlreadyAnswered` to every other, the task keeps the answer
/// of the one that was taken, and the queue tells its listeners once.
#[test]
fn answers_that_arrive_together_one_is_taken() {
    for count in [2, 8] {
        for round in 0..ROUNDS {
            let queue = queue_with_one_task();
            let mut events = queue.subscribe();
            let answers: Vec<TaskResult> = (0..count)
                .map(|number| answer(&format!("a{number}")))
                .collect();

            let outcomes = answer_together(&queue, &answers);

            let taken: Vec<usize> = (0..count).filter(|n| outcomes[*n].is_ok()).collect();
            assert_eq!(
                taken.len(),
                1,
                "{count} answers, round {round}: {outcomes:?}"
            );
            assert!(
                outcomes
                    .iter()
                    .all(|outcome| matches!(outcome, Ok(()) | Err(CompleteError::AlreadyAnswered))),
                "{count} answers, round {round}: {outcomes:?}"
            );
            let task = queue.get_task("t1").expect("the task stays");
            assert_eq!(task.status, TaskStatus::Completed);
            assert_eq!(task.result.as_ref(), Some(&answers[taken[0]]));

            let mut completions = 0;
            while let Ok(event) = events.try_recv() {
                if event.payload()["new_status"] == "completed" {
                    completions += 1;
                }
            }
            assert_eq!(completions, 1, "{count} answers, round {round}");
        }
    }
}
