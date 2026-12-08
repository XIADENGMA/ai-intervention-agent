# Review of 197ed1b9 by Muse Wonder

| ID | Severity | Where | Claim | Evidence |
|---|---|---|---|---|
| R1 | P3 | `crates/ai-intervention-agent/src/web/linger.rs:1453-1480` | `a_handed_over_wait_keeps_the_time_that_is_left` does not prove the task remains waiting until the original deadline: it would also pass if the handed-over task ended immediately when first polled. It asserts the place immediately after `drop(server)`, before the spawned task can run, and then only asserts absence after the deadline. | `assert_eq!(places.in_use(), 1, "the task holds the place"); tokio::time::advance(Duration::from_secs(5)).await; ... assert_eq!(places.in_use(), 0, ...)` |
| R2 | P3 | `crates/ai-intervention-agent/src/web/linger.rs:575` | The no-place branch sets `wait_over`, but no test combines no free place, an underlying shutdown returning `Pending`, and then `Drop`. The existing all-places test’s second connection shuts down successfully, so omission of this assignment would not be caught there. | `None => this.wait_over = true`; existing test only shows `second.shutdown()` completing at lines 1217-1222. |
| R3 | nit | `crates/ai-intervention-agent/src/service/spawn.rs:554-565` | “At most five seconds” is not a strict elapsed-time bound: 500 failed probes incur 500 sleeps, including one after the final probe, plus the time spent in each `is_port_available` call. The wait is bounded by probe count, not exactly by five seconds. | `for _ in 0..500 { if is_port_available(...).await { ... } tokio::time::sleep(...10...).await; }` |

## Earlier claims

- F1: **fixed** — a wait starts only at `linger.rs:564` when `closing.is_none() && !wait_over && owes_body()`; a drain `Pending` returns at lines 594-599 without clearing `closing`, drain termination sets `wait_over` at lines 615-616, and `Drop` returns on `wait_over` at line 638.
- F2: **fixed** — `Probe` reports vectored writes and counts them at `linger.rs:782-795`; the test requires `written == 4`, one vectored call, and receipt of `abcd` at lines 1502-1523.
- F3: **fixed** — the dropped-connection test uses a 4 KiB duplex at `linger.rs:1330-1354`, and hand-over byte and deadline preservation are tested at lines 1412-1480.
- F4: **fixed** — `a_head_that_ends_in_lf_lf_is_read` now asserts the body is owed immediately after the LF LF head at `linger.rs:896-906`.
- F5: **fixed** — `take_line` extends the accumulated line, including any CR before LF, and then unconditionally checks `line.len() <= MAX_LINE` at `linger.rs:316-324`; both size and trailer callers turn `None` into `Step::Broken` at lines 350-367.
- F6: **fixed** — `chunk_size` no longer counts significant digits; it rejects empty/non-hex input and delegates overflow detection to `u64::from_str_radix` at `linger.rs:303-310`.

## Checked and correct

- `wait_over` is not set while a drain is merely pending on reading, so the same `Closing`, place, byte count and deadline resume; after any drain exit, later `poll_shutdown` cannot create another wait and `Drop` cannot hand one over. The no-place path likewise closes rather than later taking a freed place. A pipelined request after the wait has ended is therefore not given a second wait, consistent with the documented `Connection: close` limitation.
- `take_line` has the same length rule whether LF is in the current slice or later. Content excludes LF but includes CR, exactly `MAX_LINE` passes, and `MAX_LINE + 1` fails. Both callers handle `None`; through `Framing::feed` at lines 231-236, `Step::Broken` leaves the state as `Unknown`, which owes nothing.
- `chunk_size` is equivalent for the cases named: arbitrarily many leading zeroes do not overflow the checked parse; sixteen hex digits can fit; seventeen significant digits necessarily exceed `u64`; text after the first `;` is ignored as the size; and a leading `+` is rejected because `+` is not an ASCII hex digit.
- `Probe`’s read counting, first-shutdown-pending behaviour, flush/write delegation, vectored counting and client-visible bytes are adequate for the scenarios used. The size test covers exact-limit, one-over, same-feed and piecemeal delivery; the trailer test catches the previous same-feed acceptance through the shared helper.
- The `spawn.rs` change remains honest about a held port: availability is asserted false while the original listener is still held at `spawn.rs:550-552`, and persistent unavailability after release still fails through `assert!(freed, ...)` at line 565. It can mask only transient false negatives during the bounded retry.
- In the changed non-test `linger.rs` code I found no `unsafe`, bare `unwrap()` or `expect()`; `take_line` slicing is guarded by the found LF position, and read counts are bounded through `room` and the `seen < limits.bytes` loop conditions.

## Could not check

- I could not run `cargo test` or any other command, so test behaviour above was reasoned statically rather than executed.
- I could not directly diff the worktree against `edbe1f4c`, inspect the Python oracle or contract goldens, or independently inspect the hyper/httparse sources outside the worktree; for those points I used the facts supplied in the brief.
- I could not observe a real `TcpStream` whose shutdown remains pending, or reproduce the fork/exec timing behind the `spawn.rs` flake.

## Verdict

**Sign off with notes** — I found no P1 or P2 defect in the two commits, only the test-coverage and wording notes above.
