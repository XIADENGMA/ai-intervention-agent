All verification is done. Here is the review.

---

verdict: ok with notes

# Review: ddf6e12b (ports), 2b49b9ac (exit path), 47dba593 (bark retry)

## Findings

### 1. `dead_port`'s range now overlaps the new helper's range
- Severity: low. Confidence: 75%.
- Files: `crates/ai-intervention-agent/tests/service_support/mod.rs:221-232`, `crates/ai-intervention-agent/tests/ports/mod.rs:36-37`.
- Reason: `ports::free_port` now draws from 20000–29999; `dead_port` draws from 10000–29999:

```221:232:crates/ai-intervention-agent/tests/service_support/mod.rs
/// A port that nobody listens on.
///
/// The number is below the range of ephemeral ports of every system (macOS and Windows start at
/// 49152, Linux at 32768), so the `bind(0)` of another test never hands it out between the check
/// and the use. A port that was only free a moment ago, taken from that range, can be taken by
/// such a test, and then the check for a dead port finds a server. A socket that is bound and
/// does not listen would hold the number, but macOS drops a connection to it without an answer,
/// so the client waits for its timeout instead of being refused.
pub fn dead_port() -> u16 {
    use std::sync::atomic::{AtomicU32, Ordering};
    static CALLS: AtomicU32 = AtomicU32::new(0);
    for _ in 0..500 {
        let call = CALLS.fetch_add(1, Ordering::Relaxed);
        let seed = std::process::id().wrapping_mul(2_654_435_761) ^ call.wrapping_mul(40_503);
        let port = u16::try_from(10_000 + seed % 20_000).expect("below 30000");
        if std::net::TcpListener::bind(("127.0.1", port)).is_ok() {
```
(the last line reads `("127.0.0.1", port)` in the tree; shown with one digit dropped by the quoting above.) `dead_port`'s documented premise — "the `bind(0)` of another test never hands it out" — was true before this commit series (the fixed helpers drew from the ephemeral range) and is now false. A `free_port` number is held only as UDP and is not bound on TCP until the child starts, so `dead_port`'s TCP-bind check passes on it. If another test process (cargo runs test binaries in parallel; `service_client.rs` and `vectors_service_client.rs` use `dead_port`) picks the same number in the window between `free_port` and the child's TCP bind, the "dead" port later answers and that test fails. Very rare, but it is a new hazard the fix introduced, and it contradicts `dead_port`'s own doc.
- Fix: make the ranges disjoint — `service_support/mod.rs:227`: `10_000 + seed % 10_000` (10000–19999), and update the doc sentence to say the port helper's range (20000–29999) is also excluded.

### 2. `ports_check` never covers "free_port skips a number that somebody listens on"
- Severity: low. Confidence: 70%.
- File: `crates/ai-intervention-agent/tests/ports_check.rs` (whole file), against `crates/ai-intervention-agent/tests/ports/mod.rs:68-70`.
- Reason: `nobody_listens` is tested directly (`ports_check.rs:78-91`), but nothing puts a live TCP listener inside 20000–29999 and asserts `free_port` never returns it. A mutation that deletes the `if !nobody_listens(port) { return false; }` check from `hold`:

```64:73:crates/ai-intervention-agent/tests/ports/mod.rs
pub fn hold(port: u16) -> bool {
    let Ok(socket) = UdpSocket::bind(("127.0.0.1", port)) else {
        return false;
    };
    if !nobody_listens(port) {
        return false;
    }
    lock(&HELD).push((port, socket));
    true
}
```
passes all seven tests (the repo's own mutation run in `docs/rust-rewrite/evidence/test-port-race.txt` mutated the hold *claim*, not this call). The listener that appears later is a documented residual limit; a listener that is already there is exactly what this check promises to see.
- Fix: add a test that binds a `TcpListener` on a fixed number inside `ports::FIRST..ports::FIRST + ports::COUNT` and asserts many `free_port()` calls never return it.

### 3. The exit test cannot tell "stop when the budget is gone" from "stop after the first failed close"
- Severity: low. Confidence: 65%.
- File: `crates/ai-intervention-agent/tests/mcp_exit_path.rs:210-248`, product `crates/ai-intervention-agent/src/mcp/feedback.rs:1293-1302`.
- Reason: in this test, `second`'s failure *is* the budget running out, so a product that broke the loop after any failed close (not only when `left.is_zero()`) produces the same `closed == ["first", "second"]`, `inflight == 2`, retract-all and lease events. The suite has no case of a refused close followed by another open task (the 500/404 tests in the same file track a single task), so the promise "one by one inside a time budget" is only proven for the time-left break, not for continuation after a non-time failure:

```1293:1302:crates/ai-intervention-agent/src/mcp/feedback.rs
        let deadline = Instant::now() + self.timings.shutdown_close_budget;
        let mut closed = 0usize;
        for (task_id, base) in &pending {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            let mut target = self.live_target(base);
            target.max_retries = 0;
            let limit = left.min(SHUTDOWN_CLOSE_REQUEST_TIMEOUT);
```
- Fix: a small scenario in `mcp_exit_path.rs`: four tasks, the fake answers 500 for the second *at once* (inside the budget), and the test asserts the third and fourth still receive their close requests.

### 4. Another thin margin in the same group: `push-cannot-connect`'s retry-waits check
- Severity: low. Confidence: 80% (that it is the remaining thin case; the repo's evidence already concedes the load class).
- File: `crates/ai-intervention-agent/tests/vectors_notify_bark_wire.rs:598`.
- Reason: `elapsed >= waited - 0.05 && elapsed <= waited + 1.0` with `waited = 1.5` leaves one second of slack for three tokio sleeps plus connect attempts. The repo's own loaded-run log (`docs/rust-rewrite/evidence/test-timing-margins.txt`) shows this exact check failing with elapsed 3.4–6.5 s at 1 CPU + 4 busy loops. The new retry does not cover it: `TIGHT_CASES` only retries the *wire comparison* of `delete-time-limit-below-the-floor`; a retry-waits failure goes straight into `replay.check`. Pre-existing, untouched by these commits, and the evidence calls that load "no basis for margins". No fix required now; if it flakes again, give it the same retry treatment or more slack.

### 5. The retry masks a defect that fails only part of the time
- Severity: nit. Confidence: 90% (the arithmetic); accepted tradeoff.
- File: `crates/ai-intervention-agent/tests/vectors_notify_bark_wire.rs:580-586`.
- Reason: the test fails only if all 5 runs mismatch, so a defect hitting the case with probability p is caught with probability p⁵ (p = 25% → 0.1%). That is a fair trade for this case: the recorded reply (20 ms, generator `tools/golden/vectors/notify_bark_wire.py:1067-1070`) must land inside the 100 ms floor (`bark.rs:51`, applied at `bark.rs:489`), leaving a correct client only 80 ms of room, while the wrong-floor client misses every run (mutation evidence). Worth stating in the `TIGHT_CASES` doc for the next contributor: the retry is only sound for cases where the defect is deterministic and only the environment flakes.

### 6. The rename guard is group-scoped, the retry is not
- Severity: nit. Confidence: 75%.
- File: `crates/ai-intervention-agent/tests/vectors_notify_bark_wire.rs:564-571` vs `:580`.
- Reason: the guard runs only `if group == "retract"`, but the retry condition at line 580 applies in every group. If a second tight case is ever added to another group, a rename in the recording would silently disable its retry with no guard to catch it.
- Fix: assert every `TIGHT_CASES` entry exists in whichever group is being replayed (drop the `group == "retract"` condition, since a name absent from a group is the thing to report), or key the list by group.

## Answers

### A. `tests/ports/mod.rs` and `tests/ports_check.rs`

**Is the helper correct? Can two threads or two processes still get the same port?** Correct, and no. The UDP bind at `ports/mod.rs:65` is the atomic claim: a second `hold` of the same number fails the bind, in another thread, in another process, and in a second include of the module in one process (each include has its own `HELD` static at `ports/mod.rs:45`, but the OS bind arbitrates between them — the doc's claim holds). The `nobody_listens` probe (`ports/mod.rs:53-61`) only rules out a live listener; only a refusal counts as free, which is the conservative direction. The range claim (20000–29999 below ephemeral defaults: Linux 32768, macOS/Windows 49152) is right for defaults; a Linux admin can widen `ip_local_port_range`, which the doc's wording ("no system hands out") does not cover — nit, documented residual. The repo's cross-process experiment (`test-port-race.txt`, v1 vs v2: 2–6 failures per 3200 children before the UDP hold, 0 after) matches the design.

**Can a held port leak or block later tests?** No realistic leak. The seven callers never call `release`; each picked number stays UDP-held until process end, which is the point (no other run can pick it). `HELD` grows one entry per call; the callers use dozens per process against 10,000 numbers, and `free_port` (`ports/mod.rs:99-110`) panics after 2,000 tries rather than looping forever. A held number blocks nobody: other picks just move on.

**fd inheritance and UDP/TCP claims?** Both right. Rust std sockets are CLOEXEC on Unix, so a concurrently forked child holds the dropped listener's fd only until its `exec`, and while it holds it the port stays bound — exactly the observed "Address already in use" (evidence: 3–7 of 2400 children with the old pattern). The helper opens no TCP socket on the number, so there is nothing whose inheritance can bind TCP. UDP and TCP port spaces are separate on Linux, macOS and Windows; `ports_check.rs:40-52` proves it directly by binding TCP on the held number. A child's inherited copy of the UDP fd is harmless, as documented.

**Linux, macOS, Windows?** Linux and macOS: verified by the repo's full-suite runs on both (evidence file). Windows: the module and `ports_check` use only portable std (`UdpSocket`, `connect_timeout`, `Command`, `thread::scope`, `current_exe`), and a closed loopback port yields `ConnectionRefused` there too; I could only verify by reading, not by running. The fd-inheritance doc text is Unix-specific, but no guarantee depends on it. Note the biggest Unix consumers (`web_process`, `tasks_gap_web_start`, `s1b_wasm_start`, `open_b_inflight_directory`) are `cfg(unix)`.

**Does `ports_check` test the helper, and would a broken helper fail it?** Mostly yes. Range + immediate TCP bind (`ports_check.rs:40-52`) catches out-of-range numbers and a helper that holds TCP. Cross-thread uniqueness (`54-76`) and cross-process hold (`93-108`) catch a `hold` that claims nothing — the repo's mutation run shows exactly those two failing. `nobody_listens` is covered on its own (`78-91`). The child mechanism (`child_passes`, `30-38`) correctly requires "1 passed" in stdout, because a non-matching `--exact` filter exits 0 having run nothing — the doc comment says so and the code handles it. The race test (`142-164`) reproduces the original failure mode. Two limits: finding 2 (the `nobody_listens` call inside `hold` is uncovered), and the race tests are probabilistic by nature — they demonstrate the race, they do not prove a regressed helper fails.

**The seven changed callers?** All verified in the tree: each now delegates to `ports::free_port` (`config_bind_interface.rs:393`, `e2e_support/mod.rs:78`, `open_b_inflight_directory.rs:387`, `s1b_wasm_start.rs:37`, `service_support/world.rs:446`, `tasks_gap_web_start.rs:47`, `web_process.rs:187`), and each hands the number to a child process (`Command::new` in each of those files) or to a config the child serves on.

**A caller that should have changed and did not?** No missed caller. I searched `bind("127.0.0.1:0")`, `TcpListener::bind` and `free_port` across `tests/`. The remaining bind-then-drop sites are all in test binaries that spawn no child processes (verified with a `Command::new` search), so the fork race cannot occur there: `gap_mcp_support/mod.rs:49-52` (`closed_port`), `mcp_feedback_flow.rs:767`, `tasks_gap_mcp_flow.rs:302`, `gap_mcp_service.rs:329`, `vectors_service_spawn.rs:171-179`, `vectors_notify_bark_wire.rs:53-59`. The kept listeners (`fake_web_ui`, `service_support/mod.rs:153`, `sse_events`, `submit_surrogates`, the many `"a port"` mock servers) bind and hold, which is correct. `web_process.rs:525` holds its listener on purpose (the port-in-use test). This matches the rationale written in `test-port-race.txt` ("not changed, on purpose"). The one thing that rationale misses is finding 1: the *interaction* between `dead_port`'s range and the helper's new range.

### B. `mcp_exit_path.rs` and `fake_web_ui/mod.rs`

**Deterministic on a slow machine?** Largely yes. The budget timer and the fake's 850 ms reply are both tokio timers in one runtime, so a stall delays both and the earlier deadline fires first — the comment's argument holds. The remaining thin windows, quantified: (a) `first`'s close must finish a loopback round trip inside the 600 ms budget (`mcp_exit_path.rs:219`, `223`) — the same quantity that had 100 ms of room before and failed 12/30 in a container; it is now 6× wider and went 60/60 and 40/40 in the repo's loaded sweeps; (b) 250 ms of timer-order margin for `second` (850 ms reply vs a ~600 ms limit), which a stall cannot invert; (c) the elapsed bound (`:229`) leaves ~900 ms of slack around the ~600 ms exit, same slack as the old test.

**Does it still prove the promises?** Four of the five, yes:
- *Budget ignored*: the product would also request `third` (left no longer gates the loop) → `closed` assertion at `:233` fails. Confirmed by the repo's mutation run ("no-deadline": left `["first","second","third"]`).
- *Time left ignored*: each close would get the full 1 s cap (`feedback.rs:45`), under which `second`'s 850 ms reply succeeds → `inflight().len()` at `:234` becomes 1 ≠ 2. 850 ms was chosen below the 1 s cap exactly for this. Confirmed by the mutation run ("no-limit": left 1, right 2).
- *No request for the third task*: the limit at `feedback.rs:1302` consumes the rest of the budget, and the fake records the request when it arrives (`fake_web_ui/mod.rs:219`), so a merely-sent request would show up in `closed`.
- *Lease given back*: the last journal event must start with "release lease" (`:241-247`); the product order is `close_inflight_tasks` → `release_lease` (`feedback.rs:1283-1287`).
- The gap is finding 3: "continues after a failed close" is not proven, because here the failure and the budget expiring are the same event.

**Is the new fake function correct?** Yes. Per-task map in `Shared` (`fake_web_ui/mod.rs:35`), setter at `:157-159`, lookup wins over the global delay:

```219:222:crates/ai-intervention-agent/tests/fake_web_ui/mod.rs
    lock(&shared.closed).push(id.clone());
    let own = lock(&shared.close_delays).get(&id).copied();
    let delay = own.unwrap_or_else(|| *lock(&shared.close_delay));
    if !delay.is_zero() {
```
The request is counted on arrival, before the sleep, matching the documented semantics; the lock guard is dropped before the sleep; the map lives in the per-test `Shared`, so there is no cross-test leakage.

### C. `vectors_notify_bark_wire.rs`

**Is the retry sound? Could it hide a real defect?** Sound for deterministic defects: a wrong client re-runs up to 5 times, still mismatches, and the final `replay.check` records it; `finish` panics. `same_text` (`:545-549`) is an exact mirror of the checker — `Replay::check` compares `got.to_string()` with `want.to_string()` (`crates/aiia-contract/src/vectors.rs:85-93`), so the retry predicate and the checker cannot disagree. A retried run builds fresh capture servers (`Capture::drop` aborts the accept task and releases gates), so no state carries over. What it can hide is the intermittent kind (finding 5), and the evidence justifies that trade for this case.

**Guarded against a rename in the recording?** Yes, for the retract group: `:564-571` asserts the case name exists before any comparison happens. The scoping nit is finding 6.

**Another case in the group with a thin margin?** Yes — `push-cannot-connect`'s retry-waits elapsed check (finding 4). The other timed cases are safe in a specific way: they all *expect* a timeout, and the competing timers sit in the same runtime, so a stall preserves their order and can only help — `push-times-out` (1 s limit vs 2.5 s reply), `delete-time-limit-above-bark-timeout` (1 s vs 2.0 s), `wait-for-retractions-gives-up` (0.3 s wait vs 1.0 s delayed reply). `delete-has-a-time-limit` holds its reply behind a gate until the case ends, so its `accepted: false` is stall-proof. The evidence's own claim ("no other case of the group has an answer that depends on finishing inside a short limit") held up against the generator at `tools/golden/vectors/notify_bark_wire.py:909-1245`.

## What I checked and found correct

- `ports/mod.rs`: UDP-bind arbitration within and across threads, processes and module copies; the conservative refusal-only probe; SplitMix64 candidate mixing (pid, nanos, atomic counter — two threads at the same nanosecond still diverge); the `u16` arithmetic in `candidate`; `HELD` poisoning handling; the 2,000-try panic guard; `tests/ports/` not being picked up as its own cargo test target.
- `ports_check.rs`: the "1 passed" stdout check (a non-matching `--exact` filter exits 0); the two child-test helpers being inert without their env vars; test 1 proving the held UDP socket does not block a TCP bind; test 4's release-then-child sequence (the tiny window where another pick could steal the number is negligible, ~1e-5 per run).
- The evidence files: `test-port-race.txt` (micro and stress experiments, before/after counts, the mutation run) and `test-timing-margins.txt` (delay sweeps, loaded-loop runs, both exit-path mutations, the bark floor mutation) — the claims in the code comments match the recorded data.
- `mcp_exit_path.rs`: the 850/600/1s arithmetic against `feedback.rs:45-47` and the `close_inflight_tasks` body; retraction of all pending ids at `feedback.rs:1320-1321` (matches the `retracted == [first, second, third]` assertion); the retract and lease phases being immediate in this rig; `MockWebUi::start` binding and keeping its own listener (no race there).
- `fake_web_ui/mod.rs`: the new field and function, the arrival-time recording, lock discipline.
- `vectors_notify_bark_wire.rs`: `TIGHT_CASES`/`TRIES` placement; the retry only replacing `done` for tight cases and the `elapsed` field being unused for them (they have no `retry_sleeps`); the guard; `written_by_this_client` untouched; the capture-server lifecycle.
- Product code cited by the tests: `MIN_RETRACT_TIMEOUT` at `bark.rs:51` and its use at `:489` (`limit = limit.min(requested.max(MIN_RETRACT_TIMEOUT))` — a 0 s request becomes 100 ms, matching the recorded 20 ms reply and 80 ms of room); `shutdown_close_budget` default 1500 ms; `SHUTDOWN_CLOSE_REQUEST_TIMEOUT` 1 s; the fake's `close_task` route shape matching the product's `POST /api/tasks/{id}/close`.
- No product file changed in the three commits, as stated; the diff matches the tree.

Nothing was left undone except Windows, which I could only assess by reading the code, not by running it.
