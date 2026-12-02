//! Replays `contract/vectors/tasks_queue.json.gz`: scripted sequences recorded from the Python
//! `TaskQueue`.

mod support;

#[test]
fn scripted_sequences_match_python() {
    support::replay_scenarios("tasks_queue");
}
