//! Limits and defaults that several modules share. Port of `runtime_constants.py` and
//! `task_constants.py`.

/// Default backend maximum wait time in seconds.
pub const FEEDBACK_TIMEOUT_DEFAULT: i64 = 600;
/// Minimum backend wait time in seconds.
pub const FEEDBACK_TIMEOUT_MIN: i64 = 10;
/// Maximum backend wait time in seconds.
pub const FEEDBACK_TIMEOUT_MAX: i64 = 7200;
/// Default frontend auto-resubmit countdown in seconds.
pub const AUTO_RESUBMIT_TIMEOUT_DEFAULT: i64 = 240;
/// Minimum non-zero frontend auto-resubmit countdown in seconds.
pub const AUTO_RESUBMIT_TIMEOUT_MIN: i64 = 10;
/// Maximum frontend auto-resubmit countdown in seconds.
pub const AUTO_RESUBMIT_TIMEOUT_MAX: i64 = 3600;
/// Backend buffer seconds added beyond the frontend countdown.
pub const BACKEND_BUFFER: i64 = 40;
/// Backend minimum wait time in seconds.
pub const BACKEND_MIN: i64 = 260;

/// How often an MCP process renews its lease on the Web UI, in seconds.
pub const WEB_UI_LEASE_RENEW_SECONDS: f64 = 10.0;
/// How long a lease lasts without a renewal, in seconds. Three renewals fit into this time, so
/// one late renewal does not end the lease.
pub const WEB_UI_LEASE_TTL_SECONDS: f64 = 30.0;
/// How long a Web UI that exits when unused keeps running after its last lease ended.
pub const WEB_UI_EXIT_GRACE_SECONDS: f64 = 10.0;
/// How long a new Web UI that exits when unused waits for its first lease.
pub const WEB_UI_STARTUP_GRACE_SECONDS: f64 = 30.0;

/// Longest textarea placeholder accepted for a feedback task.
pub const PLACEHOLDER_MAX_LENGTH: usize = 200;
/// Longest task tab name (`header_label`) in characters. It must fit on one line in a narrow
/// tab bar.
pub const HEADER_LABEL_MAX_LENGTH: usize = 16;
/// Longest `loop_id`, the stable loop key that the agent chooses.
pub const LOOP_ID_MAX_LENGTH: usize = 64;
/// Longest `loop_objective` or `success_criteria`.
pub const LOOP_TEXT_MAX_LENGTH: usize = 500;
/// Longest `loop_phase` or `iteration_label`.
pub const LOOP_LABEL_MAX_LENGTH: usize = 32;
/// Most distinct loops kept in the ledger. The one updated longest ago is dropped first.
pub const LOOP_HISTORY_MAX_LOOPS: usize = 20;
/// Most completed rounds kept per loop. The oldest rounds are dropped first.
pub const LOOP_HISTORY_MAX_ROUNDS: usize = 50;
/// Longest user verdict text stored per ledger round.
pub const LOOP_VERDICT_MAX_LENGTH: usize = 200;
