//! Replays `contract/vectors/tasks_restore.json.gz`: queues opened on snapshot files, some
//! written by the Python queue, some hand-made and some damaged.

mod tasks_support;

#[test]
fn restores_match_python() {
    tasks_support::replay_scenarios("tasks_restore");
}
