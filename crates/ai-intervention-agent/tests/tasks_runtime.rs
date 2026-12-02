//! What the recorded vectors cannot show: the background cleanup, the event channel and use from
//! several threads. Python runs the cleanup on a daemon thread and calls back from the thread
//! that changed the queue. Rust has a tokio task and a broadcast channel instead.

use std::sync::Arc;
use std::thread;
use std::time::Duration;

use ai_intervention_agent::clock::ManualClock;
use ai_intervention_agent::tasks::schemas::validate_payload;
use ai_intervention_agent::tasks::{
    CLEANUP_AGE_SECONDS, NewTask, TaskEvent, TaskQueue, TaskResult, TaskStatus,
};
use serde_json::json;
use tokio::sync::broadcast::error::{RecvError, TryRecvError};

const START: f64 = 1_800_000_000.0;
const PERIOD: Duration = Duration::from_millis(10);

fn queue(max_tasks: usize) -> (Arc<TaskQueue>, Arc<ManualClock>) {
    let clock = Arc::new(ManualClock::new(START));
    let queue = Arc::new(TaskQueue::new(max_tasks, None, clock.clone()));
    (queue, clock)
}

fn answer() -> TaskResult {
    match json!({"user_input": "yes", "selected_options": [], "images": []}) {
        serde_json::Value::Object(map) => map,
        _ => unreachable!("a JSON object literal"),
    }
}

/// Polls until `done` holds. A test that never reaches it fails after five seconds.
async fn wait_until(mut done: impl FnMut() -> bool) {
    for _ in 0..500 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the condition did not hold within five seconds");
}

#[tokio::test]
async fn cleanup_removes_an_answer_once_it_is_old_enough() {
    let (queue, clock) = queue(10);
    queue.add_task(NewTask::new("a", "question")).expect("add");
    queue.complete_task("a", answer()).expect("complete");
    let cleanup = queue.start_cleanup(PERIOD);

    tokio::time::sleep(PERIOD * 6).await;
    assert!(
        queue.get_task("a").is_some(),
        "an answer stays while it is younger than the age limit"
    );

    clock.advance(CLEANUP_AGE_SECONDS as f64 + 0.5);
    wait_until(|| queue.get_task("a").is_none()).await;
    cleanup.stop().await;
}

#[tokio::test]
async fn cleanup_leaves_unanswered_tasks_alone() {
    let (queue, clock) = queue(10);
    queue.add_task(NewTask::new("a", "question")).expect("add");
    let cleanup = queue.start_cleanup(PERIOD);

    clock.advance(10_000.0);
    tokio::time::sleep(PERIOD * 8).await;
    assert!(queue.get_task("a").is_some());
    cleanup.stop().await;
}

#[tokio::test]
async fn a_stopped_cleanup_does_nothing_more() {
    let (queue, clock) = queue(10);
    queue.add_task(NewTask::new("a", "question")).expect("add");
    queue.complete_task("a", answer()).expect("complete");
    let cleanup = queue.start_cleanup(PERIOD);
    cleanup.stop().await;

    clock.advance(1_000.0);
    tokio::time::sleep(PERIOD * 8).await;
    assert!(queue.get_task("a").is_some());
}

#[tokio::test]
async fn dropping_the_handle_stops_the_cleanup() {
    let (queue, clock) = queue(10);
    queue.add_task(NewTask::new("a", "question")).expect("add");
    queue.complete_task("a", answer()).expect("complete");
    drop(queue.start_cleanup(PERIOD));
    tokio::task::yield_now().await;

    clock.advance(1_000.0);
    tokio::time::sleep(PERIOD * 8).await;
    assert!(queue.get_task("a").is_some());
}

#[tokio::test]
async fn subscribers_see_status_changes_with_the_counts_after_them() {
    let (queue, _clock) = queue(10);
    let mut events = queue.subscribe();
    queue.add_task(NewTask::new("a", "first")).expect("add");
    queue.add_task(NewTask::new("b", "second")).expect("add");
    queue.complete_task("a", answer()).expect("complete");

    let mut seen: Vec<TaskEvent> = Vec::new();
    while let Ok(event) = events.try_recv() {
        seen.push(event);
    }
    let moves: Vec<(&str, Option<TaskStatus>, TaskStatus)> = seen
        .iter()
        .map(|event| (event.task_id.as_str(), event.old_status, event.new_status))
        .collect();
    assert_eq!(
        moves,
        [
            ("a", None, TaskStatus::Active),
            ("b", None, TaskStatus::Pending),
            ("a", Some(TaskStatus::Active), TaskStatus::Completed),
            ("b", Some(TaskStatus::Pending), TaskStatus::Active),
        ]
    );

    // One answer moves two tasks, and both events carry the counts after both moves.
    let counts: Vec<(usize, usize, usize)> = seen
        .iter()
        .map(|event| {
            (
                event.stats.pending,
                event.stats.active,
                event.stats.completed,
            )
        })
        .collect();
    assert_eq!(counts, [(0, 1, 0), (1, 1, 0), (0, 1, 1), (0, 1, 1)]);
    assert_eq!(events.try_recv().unwrap_err(), TryRecvError::Empty);
}

#[test]
fn every_event_payload_fits_the_task_changed_schema() {
    let (queue, _clock) = queue(10);
    let mut events = queue.subscribe();
    queue.add_task(NewTask::new("a", "first")).expect("add");
    queue.add_task(NewTask::new("b", "second")).expect("add");
    queue.complete_task("a", answer()).expect("complete");
    queue.remove_task("b").expect("remove");

    let mut seen = 0;
    while let Ok(event) = events.try_recv() {
        let payload = event.payload();
        assert_eq!(
            validate_payload("task_changed", Some(&payload)),
            Vec::<String>::new(),
            "{payload}"
        );
        seen += 1;
    }
    assert_eq!(
        seen, 5,
        "two adds, a completion with a promotion, a removal"
    );
}

#[tokio::test]
async fn every_subscriber_gets_every_event() {
    let (queue, _clock) = queue(10);
    let mut first = queue.subscribe();
    let mut second = queue.subscribe();
    queue.add_task(NewTask::new("a", "question")).expect("add");

    let from_first = first.recv().await.expect("event");
    let from_second = second.recv().await.expect("event");
    assert_eq!(from_first.payload(), from_second.payload());
}

#[tokio::test]
async fn a_slow_subscriber_is_told_that_it_missed_events() {
    let (queue, _clock) = queue(5_000);
    let mut events = queue.subscribe();
    for index in 0..2_000 {
        queue
            .add_task(NewTask::new(format!("t{index}"), "question"))
            .expect("add");
    }
    match events.recv().await {
        Err(RecvError::Lagged(missed)) => assert!(missed > 0),
        other => panic!("expected a lag notice, got {other:?}"),
    }
    let newest = events.recv().await.expect("the events that are still held");
    assert!(newest.task_id.starts_with('t'));
}

#[tokio::test]
async fn changes_without_a_subscriber_are_not_an_error() {
    let (queue, _clock) = queue(10);
    queue.add_task(NewTask::new("a", "question")).expect("add");
    queue.complete_task("a", answer()).expect("complete");
    assert_eq!(queue.get_task_count().completed, 1);
}

#[test]
fn a_task_that_was_read_does_not_change_under_the_reader() {
    let (queue, _clock) = queue(10);
    queue.add_task(NewTask::new("a", "question")).expect("add");
    let before = queue.get_task("a").expect("task");
    queue.complete_task("a", answer()).expect("complete");

    assert_eq!(before.status, TaskStatus::Active);
    assert!(before.result.is_none());
    let after = queue.get_task("a").expect("task");
    assert_eq!(after.status, TaskStatus::Completed);
    assert!(after.result.is_some());
}

#[test]
fn threads_can_share_one_queue() {
    let (queue, _clock) = queue(1_000);
    let workers: Vec<_> = (0..8)
        .map(|worker| {
            let queue = Arc::clone(&queue);
            thread::spawn(move || {
                for index in 0..50 {
                    let id = format!("w{worker}-{index}");
                    queue
                        .add_task(NewTask::new(id.clone(), "question"))
                        .expect("add");
                    if index % 2 == 0 {
                        queue.complete_task(&id, answer()).expect("complete");
                    }
                    let _ = queue.get_all_tasks_with_stats();
                }
            })
        })
        .collect();
    for worker in workers {
        worker.join().expect("a worker finished");
    }

    let counts = queue.get_task_count();
    assert_eq!(counts.total, 400);
    assert_eq!(counts.completed, 200);
    assert_eq!(counts.active, 1);
    assert_eq!(counts.pending, 199);
}
