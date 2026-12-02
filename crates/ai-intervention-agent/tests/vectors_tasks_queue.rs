//! Replays `contract/vectors/tasks_queue.json.gz`: scripted sequences recorded from the Python
//! `TaskQueue`.

mod tasks_support;

#[test]
fn scripted_sequences_match_python() {
    tasks_support::replay_scenarios("tasks_queue");
}
