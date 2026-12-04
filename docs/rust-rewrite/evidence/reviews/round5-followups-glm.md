All evidence gathered. Here is the report.

---

verdict: ok with notes

# Review of f0fa756b, b200aa9a, 2744e82a, 1e457d02

I read the full diff, every file it touches, the covered product code (`src/mcp/feedback.rs`, `src/notify/providers/bark.rs`, `src/mcp/taskid.rs`), the helpers the tests lean on (`e2e_support/mod.rs`, `aiia-contract/src/vectors.rs`), and the recorded evidence in `docs/rust-rewrite/evidence/` (including the mutation log `test-review-followups.txt` and `test-e2e-restart-race.txt`, which reran wrong products against these exact tests). I could not run anything; where I rely on the recorded runs instead of my own reading, I say so.

## A. `retract_limit` in `src/notify/providers/bark.rs` — no findings

The old code and the new one are the same function for every input. I checked by algebra at each asked point (`bark.rs:290-296`, floor at `:50`):

- `None` → `base` (old: no adjustment; new: `None => base`).
- `Some(0)`, below the floor, at the floor → `base.min(MIN_RETRACT_TIMEOUT)` = 100 ms (base ≥ 1 s at the only caller, `timeout_seconds` floors at 1, `:286-288`, `:497-499`).
- Between floor and base → `requested`; at base → base; above base → base.

`Duration::min`/`max` are total orders with no panic path, and the caller can never produce NaN (Python's odd `max(NaN, 0.1)` behavior is unreachable for `Duration`). No caller input makes old and new differ. Matches `min(seconds, max(float(timeout), 0.1))`.

The four unit tests (`:928-958`) pin it. Wrong versions and the test that catches each:

- Floor of 50 ms → `the_floor_of_a_time_limit_is_100_ms_as_in_python` and `a_time_limit_below_the_floor_is_lifted_to_it`. Confirmed by mutation 4 in the evidence log: both fail, and the wire test passes — which also confirms the new comment that the wire case cannot tell 50 from 100.
- No floor → `a_time_limit_below_the_floor_is_lifted_to_it` (`Some(0)` → 0 ms ≠ 100 ms). The evidence log's mutation 5 shows the wire test catches it too after 5 runs.
- Floor but no cap → `a_time_limit_from_the_floor_up_is_kept_and_bark_timeout_caps_it` (60 s ≠ base 3 s).
- `requested` ignored → the same test (`Some(101ms)` would return base).
- `max`/`min` swapped (e.g. `base.max(requested.min(MIN))`) → `a_time_limit_below_the_floor_is_lifted_to_it` (10 s ≠ 100 ms).

## B. `tests/e2e_stories.rs` — no findings

- The product writes `event=task.notified` in exactly one place, `src/mcp/feedback.rs:1002-1010`, after the `reply.status == 200` check at `:1001` (a non-200 returns through `refused_task`, which logs `event=task.failed ... stage=notify reason=http_{status}`, `:1070-1074`; a transport error logs `reason=httpx_error:...` and ends the call, `:977-998`). So the new wait (`e2e_stories.rs:469-479`) can only pass after the 200 reply arrived. That closes exactly the race of Linux run 6 (evidence `test-e2e-restart-race.txt`: kill cut the reply → `RemoteProtocolError` → `task.failed stage=notify` → no second Web UI → 90 s timeout).
- Wrong-line matches: this MCP process makes one call; ids are `<prefix>-<uuid4>` (`taskid.rs:79-96`), so one id cannot be a prefix of another, and the log file is created fresh per `Mcp::start` (`e2e_support/mod.rs:752-780`) — no line can predate the task. The search string includes the `event=task.notified task_id=` prefix, so `task.created`/`task.failed` lines of the same id cannot match.
- `task_id` is the one from the Web UI's own task listing for the single prompt; `mcp.log_text()` is the stderr log of the MCP process (`e2e_support/mod.rs:909-911`), which is the process that writes the line — the Web UI writes `logs/web_ui.log`. Line format (`event=task.notified task_id=... host=... port=...` written verbatim at info level) is confirmed by `gap_mcp_events.rs:44-113` and by the recorded Linux failure log.
- The story still proves its name: the kill now lands while the call waits, and the story then demands revive + restore. Recorded proof: mutation 7 (Web UI holds the POST reply 300 ms) — old story fails with the exact signature, fixed story passes in 7 s; stress runs before 94/96, after 200/200 with 16 busy loops.
- Remaining flakiness: (1) the kill can land between the log line and the end of the notifier dispatch (`post_task` awaits the notifier after logging, `feedback.rs:1011-1036`) — harmless, nothing fails the call there; (2) the auto-resubmit countdown would have to expire during the ~6 s outage — needs a near-zero countdown, not what the config template gives; (3) `started_web_ui_pids().len() == 2` is exact and would spin to timeout only if the revived Web UI also died. All small, none new.

## C. ports files — no defects; two nits (issues 1, 2 below)

- The child-process design is sound: the child runs `--exact <test> --test-threads=1` (`ports_check.rs:31-39`), starts no children of its own, and after `exec` holds nothing of the parent (std sockets are CLOEXEC); the parent's held numbers only make the child's `free_port` retry. The evidence log shows the first, in-process version of this test failing 137/160 and the child version passing 1280/1280 under 16 busy loops.
- Pass-when-wrong: a `hold` that ignores listeners fails `assert!(!ports::hold(port))` — mutation 1 failed there 3/3 runs. A broken `release` fails the second `assert!(ports::hold(port))`, because the child's own UDP hold would still block the number.
- Fail-when-right: only external interference (issue 2) or 20 failed binds in a row.
- The bounded waits hide nothing. `nobody_listens_soon` (2 s, `ports_check.rs:84-92`) wraps a pure TCP probe — the helper's hold/release plays no part, and a wrong probe dies on the first assert. `child_passes_soon` (3 s, `:107-121`) cannot hide a release that never lets go: while the parent's UDP socket is open, every child run fails deterministically (UDP `EADDRINUSE`), so all retries fail inside 3 s and the assert fires — the evidence notes the same, and the 3 s wait exists precisely because this test once failed while a copy of the socket sat in another thread's forked child.
- `dead_port` overlap: `10_000 + seed % 10_000` → 10000..=19999 (`service_support/mod.rs:229`), helper 20000..=29999 (`ports/mod.rs:44-45`) — disjoint in every case, still below every ephemeral range. The overlap mattered in the same process too: `service_support` binaries include the helper (`mod.rs:5` + `world.rs:27-28`), and the helper's UDP hold does not block `dead_port`'s TCP bind check, so an old pick could hand out as "dead" a number another test held for a child about to listen. The fix and its comment are right.
- `gap_mcp_token.rs`: right. The old `bind((host,0))`-and-drop had the fd-inheritance race inside this binary (many `#[tokio::test]`s spawn `RealUi` children concurrently, `gap_mcp_token.rs:539-553`); a held UDP socket is inherited harmlessly (`ports/mod.rs:14-19`). `TcpListener` is gone from the imports with no remaining use (grep). The 127.0.0.1-probe blind spot for the LAN bind is the earlier, declined finding and I do not re-report it.

## D. `tests/mcp_exit_path.rs`, `tests/fake_web_ui/mod.rs` — no defects; one nit (issue 3)

- The 550 ms lower bound is safe with a correct product. The deadline is start+600 ms (`feedback.rs:1296`); `second`'s close gets `left = deadline − now` (`:1297-1299`) and a tokio timer never fires early, so `second`'s close ends no earlier than the deadline — whether it times out at ~600 ms or the 850 ms reply wins, which only makes the elapsed time larger. std `Instant` and tokio use the same monotonic clock. Recorded proof: mutation 3 (budget ÷ 6) fails at exactly `mcp_exit_path.rs:260`, and mutation 3b (the bound removed) passes on that same broken product — the bound earns its place.
- The new test proves its name. `closed()` records arrivals before any status/delay handling (`fake_web_ui/mod.rs:224-228`), so `["first","second","third","fourth"]` proves all four were asked; `untrack` happens only on 200/404 (`feedback.rs:1302-1306`), so `inflight().len() == 1` proves first/third/fourth closed and only `second` stayed; `retract_pushes_at_exit` retracts every pending id in order (`:1321-1323`, `:1332-1345`); the last event is the lease because `shutdown` runs closes → retracts → `release_lease` (`:1282-1285`). It fails on the stopped-at-first-refused-close product — mutation 2: `left: ["first","second"] right: ["first","second","third","fourth"]`.
- `answer_close_of` is correct (`fake_web_ui/mod.rs:152-155`, `:224-241`): per-task status wins over the global, both absent → 200 and the task removed; per-task delay is handled the same way as before.

## E. `tests/vectors_notify_bark_wire.rs` — no findings

- Keyed correctly: `[("retract", "delete-time-limit-below-the-floor")]` at `:47`; the retract group is replayed by `retractions_keep_the_order_of_python` (`:686-689`). The has-case check (`:571-582`) now runs for every group but asserts only this group's entries, so other groups assert nothing — the same guarantee as the old `if group == "retract"`. The rename guard still fires: mutation 6 — "the recording has no case called a-name-the-recording-does-not-have in the group retract".
- `"runs": tries` is safe. `Replay::check` (`crates/aiia-contract/src/vectors.rs:84-96`) compares only `got` vs `want`; `input` is rendered into the failure message and nothing else. Non-tight cases now also carry `"runs": 1` — equally harmless. The `eprintln` on retry is diagnostic noise only.
- I could not read the gzipped recording by hand; the case name is confirmed by the recorded stress run ("bark wire retract: ... took 5 runs") and by the pre-existing check from 47dba593 that asserted the same name against the same recording.

## Issues

1. **Header counts three child tests but describes two.** Severity: nit. Confidence: 95%. `tests/ports_check.rs:3-8`. The header was changed from "Two" to "Three tests start child processes" but the new listener test got no sentence (it has good doc comments of its own). Fix: add one sentence, e.g. "The third one shows that a listener on a number of the range makes `hold` say no, and that the end of the listener frees the number."

2. **The listener child test does not retry after the listener is dropped.** Severity: nit. Confidence: 70% (mechanism verified by reading; failure not observed — the 1280-run evidence was clean). `tests/ports_check.rs:140-161`. The 20-round loop retries only a failed bind. After a successful bind, an unrelated program that binds the number in the microseconds between `drop(listener)` and `ports::hold(port)` fails the child and the parent test with no retry. This is the documented residual risk of the helper (`ports/mod.rs:22-28`), so the maintainer may again decline. Fix: on the second `hold` failure, `continue` the loop (with the listener already dropped) instead of asserting.

3. **The budget-test comment overstates what a stall does.** Severity: nit. Confidence: 60% (tokio's `Timeout` poll order is from memory — its source is outside the workspace; I could not verify by reading or running). `tests/mcp_exit_path.rs:258-259`. The added comment says "the timer of the budget is the earlier one", implying the timeout always wins a stall. If tokio's `Timeout` polls the inner (HTTP) future before the sleep, a ≥250 ms thread starvation lets the 850 ms reply win instead: `second` would close successfully and `inflight().len()` would be 1, not 2. The new lower bound is safe in both branches (elapsed ≈ 850 ms ≥ 550 ms), and the exposure belongs to commit 2b49b9ac, not this one. Fix, if wanted: reword the comment to promise only the lower bound, which is what it proves.

## What I could not do

- Run anything, including the mutation script; the "confirmed by mutation" statements above are reads of the recorded logs in `docs/rust-rewrite/evidence/`, not my own runs.
- Decompress `contract/vectors/notify_bark_wire.json.gz` by hand; the case name check in E rests on the evidence logs and on the pre-existing check from 47dba593.
- Read tokio's source for issue 3 (outside the workspace).
