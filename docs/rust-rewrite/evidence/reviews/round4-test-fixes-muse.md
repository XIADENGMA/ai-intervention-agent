verdict: ok with notes

## A. `tests/ports/mod.rs` and `tests/ports_check.rs`

### Issues

**A1. One real-child caller still uses the dropped-listener pattern**
- Severity: low
- Confidence: 90%
- File: `crates/ai-intervention-agent/tests/gap_mcp_token.rs:533`
- Reason: `RealUi::start` binds `(host, 0)`, drops the temporary listener when it reads the port, and then spawns the product binary. That is the same pattern the helper removes. The host here is a LAN address, so the present helper, which probes and holds only `127.0.0.1`, is not a complete drop-in.
- Fix: add a `free_port_on(host)` form that UDP-binds and probes that host, or use `ports::free_port()` there with the LAN-only-listener blind spot documented.

**A2. Held ports accumulate for the life of a test process**
- Severity: low
- Confidence: 95%
- File: `crates/ai-intervention-agent/tests/ports/mod.rs:45`
- Reason: `HELD` keeps every UDP socket until process exit, and the seven changed callers never call `release` (`ports/mod.rs:76`). This is safe for the present test counts, but a long test binary that allocates many ports keeps one descriptor and one number per allocation, even after its child server has died.
- Fix: tie release to the child/server guard where the lifetime is known, or document an allocation budget for test binaries that call `free_port` in a loop.

**A3. The probe proves “no loopback listener”, not “the caller can bind”**
- Severity: low
- Confidence: 70%
- File: `crates/ai-intervention-agent/tests/ports/mod.rs:53`
- Reason: `nobody_listens` connects only to `127.0.0.1`. A listener bound only to a LAN or IPv6 address can be missed, while a changed caller binds a wildcard address (`config_bind_interface.rs:540`). On Linux and Windows a bound but non-listening TCP socket also refuses the connection, so it is counted as free although a later bind fails. Windows excluded port ranges weaken the claim further, because the range guarantee is only the default dynamic range.
- Fix: give the helper a target-host form for non-loopback callers and state that the guarantee is for default port ranges; keep a caller-side retry on “address in use” for the residual check/use race.

**A4. `ports_check.rs` does not deterministically test two promises**
- Severity: low
- Confidence: 90%
- File: `crates/ai-intervention-agent/tests/ports_check.rs:78`
- Reason: the listener test calls `nobody_listens` directly on an ephemeral port. It never asks `hold` or `free_port` to reject a listening port inside 20000..29999, so breaking that check in `hold` (`ports/mod.rs:64`) would not be caught reliably. The child race test (`ports_check.rs:142`) runs 320 children and is probabilistic; at the old failure rate it can pass by chance.
- Fix: add a deterministic test that binds a listener on a free in-range port and asserts `!ports::hold(port)`. Keep the child test as a smoke test.

### Checked and found correct

- Two threads or two processes cannot be given the same number by the helper. The UDP socket is bound before the probe and before the `HELD` push (`ports/mod.rs:64`), so the OS rejects a second bind even across separate includes of the module in one process. Collisions only cost a retry (`ports/mod.rs:99`).
- The UDP/TCP claim is right. UDP and TCP numbers are separate, and `ports_check.rs:49` binds a TCP listener on a UDP-held number.
- The fd-inheritance account is right on Unix. The helper creates no TCP listener on the candidate number, so there is no listening descriptor for a forked child to copy until `exec`. Its probe socket is a client socket with an ephemeral local port, not the candidate.
- The default ephemeral ranges are stated correctly for Linux (32768), macOS (49152) and Windows (49152) at `ports/mod.rs:11`, subject to A3.
- `release` drops the holding socket (`ports/mod.rs:76`). Ports are freed by the OS at process exit.
- All seven changed callers delegate correctly: `config_bind_interface.rs:392`, `e2e_support/mod.rs:77`, `open_b_inflight_directory.rs:386`, `s1b_wasm_start.rs:36`, `service_support/world.rs:444`, `tasks_gap_web_start.rs:46`, and `web_process.rs:186`. The two `#[path]` includes resolve to the same helper file.
- I checked the other `TcpListener::bind` sites. Most keep the listener and serve on it, for example `fake_web_ui/mod.rs:75` and `service_support/mod.rs:153`. The `closed_port`/`dead_port` helpers name a port that must refuse, and no child is started on them. `vectors_notify_bark_wire.rs:53` is used for a dead port and an in-process late server, so it does not have the child-process failure mode, only the ordinary check/use race.

## B. `mcp_exit_path.rs` and `fake_web_ui/mod.rs`

### Issues

**B1. Two timing windows remain, and the exact “time left” is not measured**
- Severity: low
- Confidence: 85%
- File: `crates/ai-intervention-agent/tests/mcp_exit_path.rs:218`
- Reason: `first` must still finish inside the 600 ms budget; if it does not, `second` may never be sent and the test fails. The `second` margin is 250 ms (850 ms reply against a 600 ms budget). The test also has only an upper elapsed bound, so a product that gave `second` far less than the remaining time, but still enough to miss 850 ms, would pass.
- Fix: add a lower elapsed bound near the budget, for example asserting at least about 550 ms, so a much-too-short wait for `second` is caught. Full determinism is not possible in a real-time test.

**B2. The lease assertion proves a call, not a received release**
- Severity: low
- Confidence: 90%
- File: `crates/ai-intervention-agent/tests/mcp_exit_path.rs:241`
- Reason: the journal records “release lease” before the inner provider is called (`mcp_exit_path.rs:76`), and the rig never took a lease from the fake Web UI. The fake also keeps no lease-release hit count. A release that failed or did nothing would still pass this assertion.
- Fix: record lease and release hits in `MockWebUi`, take a lease in the rig, and assert that the release hit arrived last.

### Checked and found correct

- The product promise is as the test describes. `close_inflight_tasks` sets one deadline, breaks when no time is left, and gives each close `left.min(1s)` (`crates/ai-intervention-agent/src/mcp/feedback.rs:1293`). Only a 200 or 404 untracks a task (`feedback.rs:1303`). All pending ids are retracted afterwards (`feedback.rs:1320`), and `shutdown` then releases the lease (`feedback.rs:1282`).
- The test would fail if the product ignored the budget: `second` would succeed or `third` would be requested, so `closed()` would differ at `mcp_exit_path.rs:232`.
- The test would fail if the product ignored the time left and gave each close the full 1 s: `second` answers after 850 ms, so it would be closed and `inflight().len()` would be 1, not 2 (`mcp_exit_path.rs:233`).
- The test still proves the main outcomes: `first` closed, `second` attempted and left open, no request for `third`, retractions for all three, and `release_lease` called last (`mcp_exit_path.rs:232`).
- `delay_close_reply_of` is correct. It stores a per-task delay (`fake_web_ui/mod.rs:156`), the per-task value wins over the global delay, including a stored zero, and the close is recorded on arrival before the delay (`fake_web_ui/mod.rs:216`). With no entry, the old global-delay behaviour is unchanged.

## C. `vectors_notify_bark_wire.rs`

### Issues

**C1. The blanket retry can hide an intermittent defect or an intermediate wrong floor**
- Severity: medium
- Confidence: 85%
- File: `crates/ai-intervention-agent/tests/vectors_notify_bark_wire.rs:580`
- Reason: any mismatch of the whole result is rerun, the earlier tries are not logged, and only the last run is checked. The claim “a client that is wrong about the floor misses it every time” holds for a 0 ms floor, but not for a floor of, say, 50 ms: the server answers after 20 ms and the product lifts the limit with `requested.max(MIN_RETRACT_TIMEOUT)` (`crates/ai-intervention-agent/src/notify/providers/bark.rs:488`), so a 50 ms floor normally succeeds. An intermittent race can also pass once in five tries and leave no trace.
- Fix: retry only when the mismatch is exactly the expected timing shape, for example `accepted: false` against `accepted: true` with otherwise identical requests, and print how many tries were needed. A direct test of the 100 ms floor is needed to prove the exact value.

**C2. Another case in the retract group has a thin margin that the retry does not cover**
- Severity: low
- Confidence: 80%
- File: `crates/ai-intervention-agent/tests/vectors_notify_bark_wire.rs:592`
- Reason: `push-cannot-connect` carries `retry_sleeps`, and its elapsed time must be at most the recorded waits plus 1.0 s. That check is made after the tight-case retry, and the retry trigger only compares `got` with `want`, so a slow machine can still fail the group on elapsed time even when every case result matches.
- Fix: give the retry-waits check its own documented tolerance or rerun rule, separate from `TIGHT_CASES`.

**C3. The retry is not limited to the retract group**
- Severity: nit
- Confidence: 95%
- File: `crates/ai-intervention-agent/tests/vectors_notify_bark_wire.rs:564`
- Reason: the rename guard runs only for `group == "retract"`, but the retry condition at line 580 runs in every group. A case with the same name in another group would also get five tries.
- Fix: add `group == "retract"` to the retry condition, or make the tight-case list per-group.

### Checked and found correct

- `TRIES` means five runs in all: one first run plus up to four reruns (`vectors_notify_bark_wire.rs:580`).
- Each rerun is a fresh `run_case`, so servers, provider and elapsed time are not mixed between tries (`vectors_notify_bark_wire.rs:379` and `vectors_notify_bark_wire.rs:511`).
- `same_text` matches how `Replay::check` compares, as JSON text with key order kept (`crates/aiia-contract/src/vectors.rs:83`).
- `TIGHT_CASES` is guarded against a rename in the recording. For the retract group the test asserts that the named case exists before any case is checked (`vectors_notify_bark_wire.rs:564`). A renamed or removed case fails loudly there.
- A client with the floor removed entirely is still caught: with a 0 ms requested limit it cannot wait for the 20 ms answer, so all five runs differ.
- The other retract cases that expect a timeout have wide margins: a 0.5 s limit against a held reply (`tools/golden/vectors/notify_bark_wire.py:1059`), a 1 s cap against a 2 s reply (`tools/golden/vectors/notify_bark_wire.py:1068`), and a 0.3 s wait against a 1.0 s delete (`tools/golden/vectors/notify_bark_wire.py:1083`). A slow machine helps those outcomes rather than hurting them, apart from C2.
