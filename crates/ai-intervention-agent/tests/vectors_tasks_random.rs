//! Replays `contract/vectors/tasks_random.json.gz`: seeded random sequences recorded from the
//! Python `TaskQueue`, with a state digest after every step.

mod tasks_support;

#[test]
fn random_sequences_match_python() {
    tasks_support::replay_scenarios("tasks_random");
}
