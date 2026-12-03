//! Replays `contract/vectors/tasks_gap_queue.json.gz`: the calls of the Python tests for the loop
//! text that carries over, the loop fields and their ledger, the typing extensions, the header
//! label and the explicit timeout, with the values the tests use.
//!
//! Locks the queue cases of `tests/test_loop_context_carries_over_r803.py`,
//! `tests/test_feat_loop_engineering_p1.py`,
//! `tests/test_typing_extension_keeps_the_task_alive_r883.py` (`TestTaskModel` and the horizon
//! case of `TestNumbersAgree`), `tests/test_feat_countdown_extend.py`,
//! `tests/test_feat_mining3_header_chip.py` and
//! `tests/test_task_timeout_explicit_guard_r702.py` (`TestExplicitTimeoutSkipsHotReloadSync`,
//! `TestExplicitFlagPersistenceRoundTrip`).

mod tasks_support;

use ai_intervention_agent::constants::{
    BACKEND_BUFFER, HEADER_LABEL_MAX_LENGTH, LOOP_HISTORY_MAX_LOOPS, LOOP_HISTORY_MAX_ROUNDS,
    LOOP_ID_MAX_LENGTH, LOOP_LABEL_MAX_LENGTH, LOOP_TEXT_MAX_LENGTH, LOOP_VERDICT_MAX_LENGTH,
    PLACEHOLDER_MAX_LENGTH,
};
use ai_intervention_agent::web::task_view::{
    COUNTDOWN_EXTEND_DEFAULT_SECONDS, COUNTDOWN_EXTEND_REASONS, COUNTDOWN_EXTEND_SECONDS_MAX,
    COUNTDOWN_EXTEND_SECONDS_MIN, COUNTDOWN_EXTENDS_MAX, COUNTDOWN_TYPING_EXTENDS_MAX,
};
use aiia_contract::vectors::{self, Replay};
use serde_json::json;

/// The seconds that the page waits before it asks for a typing extension (`TYPING_HOLD_TRIGGER_S`
/// of the page). A probe of the agent side that lands just after the page asked still sees one
/// second less.
const TYPING_HOLD_TRIGGER_S: i64 = 15;

#[test]
fn scripted_sequences_match_python() {
    tasks_support::replay_scenarios("tasks_gap_queue");
}

#[test]
fn the_limits_are_the_ones_of_python() {
    let data = vectors::load("tasks_gap_queue").expect("load vectors");
    let want = &data["constants"];
    let got = json!({
        "COUNTDOWN_EXTENDS_MAX": COUNTDOWN_EXTENDS_MAX,
        "COUNTDOWN_EXTEND_DEFAULT_SECONDS": COUNTDOWN_EXTEND_DEFAULT_SECONDS,
        "COUNTDOWN_EXTEND_SECONDS_MIN": COUNTDOWN_EXTEND_SECONDS_MIN,
        "COUNTDOWN_EXTEND_SECONDS_MAX": COUNTDOWN_EXTEND_SECONDS_MAX,
        "COUNTDOWN_TYPING_EXTENDS_MAX": COUNTDOWN_TYPING_EXTENDS_MAX,
        "COUNTDOWN_EXTEND_REASONS": COUNTDOWN_EXTEND_REASONS,
        "HEADER_LABEL_MAX_LENGTH": HEADER_LABEL_MAX_LENGTH,
        "LOOP_ID_MAX_LENGTH": LOOP_ID_MAX_LENGTH,
        "LOOP_TEXT_MAX_LENGTH": LOOP_TEXT_MAX_LENGTH,
        "LOOP_LABEL_MAX_LENGTH": LOOP_LABEL_MAX_LENGTH,
        "LOOP_HISTORY_MAX_LOOPS": LOOP_HISTORY_MAX_LOOPS,
        "LOOP_HISTORY_MAX_ROUNDS": LOOP_HISTORY_MAX_ROUNDS,
        "LOOP_VERDICT_MAX_LENGTH": LOOP_VERDICT_MAX_LENGTH,
        "PLACEHOLDER_MAX_LENGTH": PLACEHOLDER_MAX_LENGTH,
        "BACKEND_BUFFER": BACKEND_BUFFER,
    });
    let mut replay = Replay::new();
    for (name, wanted) in want.as_object().expect("constants") {
        // The probe limit lives in the agent side of the MCP server, where no test can read it.
        if name == "DEADLINE_EXTENSION_PROBE_MAX" {
            continue;
        }
        replay.check("constant", &json!(name), &got[name], wanted);
    }
    replay.finish("tasks_gap_queue constants");
}

/// The page may hold a task for `COUNTDOWN_TYPING_EXTENDS_MAX` extensions of 60 seconds. The
/// agent side probes the task at most 50 times, each probe waiting at least the trigger window
/// minus one second plus the backend buffer. The probes must outlast the holding, or the agent
/// would close a task that the page still holds.
#[test]
fn the_probes_outlast_what_the_page_may_hold() {
    let data = vectors::load("tasks_gap_queue").expect("load vectors");
    let probes = data["constants"]["DEADLINE_EXTENSION_PROBE_MAX"]
        .as_i64()
        .expect("probe maximum");
    let shortest_probe_wait = TYPING_HOLD_TRIGGER_S - 1 + BACKEND_BUFFER;
    let typing_horizon = COUNTDOWN_TYPING_EXTENDS_MAX * COUNTDOWN_EXTEND_DEFAULT_SECONDS;
    assert!(
        typing_horizon < probes * shortest_probe_wait,
        "the page may hold for {typing_horizon} s but {probes} probes cover {} s",
        probes * shortest_probe_wait
    );
}
