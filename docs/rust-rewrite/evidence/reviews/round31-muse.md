# Review of edbe1f4c by Muse Wonder

| ID | Severity | Where | Claim | Evidence |
|---|---|---|---|---|
| F1 | P3 | `crates/ai-intervention-agent/src/web/linger.rs:600-610` | `poll_shutdown` discards `Closing` before the inner shutdown completes. If that shutdown returns `Pending` while a body is still owed, the next poll creates a fresh `Closing` at lines 556–563, restarting `seen`, `IDLE`, and `TOTAL` and retaking a place. This is latent for a `Pending`-capable stream; the production wiring found uses `Lingering<TcpStream>`. | `this.closing = None;` is followed by `Poll::Pending => Poll::Pending`. |
| F2 | P3 | `crates/ai-intervention-agent/src/web/linger.rs:803-807` | `a_head_that_ends_in_lf_lf_is_read` is vacuous: an unrecognised head is also in `State::Head`, which does not owe a body, so the test passes even if LF LF is never recognised. It needs an intermediate assertion that the announced body is owed, as the LF CRLF test has. | It feeds `...Content-Length: 3\n\nabc` and only asserts `!framing.owes_body()`. |
| F3 | P3 | `crates/ai-intervention-agent/src/web/linger.rs:1237-1243` | `vectored_writes_reach_the_client` does not prove vectored delegation. It accepts a write of only the first slice, which is also what the default non-vectored `poll_write_vectored` behaviour would produce, and never asserts `is_write_vectored()` or that both slices are written. | `assert!(written > 0)`; it then reads only `written` bytes and compares `&b"abcd"[..written]`. |
| F4 | P3 | `crates/ai-intervention-agent/src/web/linger.rs:1193-1212` | No test covers the `Drop` hand-over limits. The dropped-connection test drops before any `poll_shutdown` creates a `Closing`, and then completes a 20,000-byte body immediately; it would still pass if the task restarted `seen` or the deadline, or if `read_to_the_end` had no total timeout. The trickle and byte-limit tests exercise direct `shutdown()`, not the spawned task. | `drop(server)` at line 1198 is followed immediately by the full body write and client shutdown. |
| F5 | nit | `crates/ai-intervention-agent/src/web/linger.rs:337-368` | `MAX_LINE` is not a hard longest line as stated at lines 71–72. The length check runs only when no LF is present in the current feed; a longer size or trailer line whose LF arrives in the same feed is extended and parsed or cleared without any length check, so acceptance depends on segmentation. | `line.extend_from_slice(&bytes[..at]);` then `chunk_size(...)`; `return if line.len() > MAX_LINE` appears only in the no-LF branch. |

## Earlier claims

- (a) `fixed` — `TOTAL` is defined at `linger.rs:51-53`, the deadline is polled before reads at 571–574, the spawned drain is bounded by `timeout_at` at 669–680, and a handed-over drain keeps its deadline at 633–640.
- (b) `fixed` — `after_head` has no `Expect`/`waiting` branch and returns a chunked state from the head at 278–284; the chunked `Expect` case is tested at 763–768.
- (c) `fixed` — each `Transfer-Encoding` line overwrites `chunked` from its last coding at 278–280, and non-chunked final codings become `State::Unknown` at 283–287; cases are tested at 770–791.
- (d) `fixed` — `head_end` accepts LF followed by LF or CRLF at 244–255; LF CRLF is substantively tested at 794–800, although the LF LF test is weak under F2.
- (e) `fixed` — `chunk_size` counts only significant digits and rejects more than 16 at 304–311; leading zeros are tested at 811–818.
- (f) `fixed` — `room` caps each read at the remaining byte allowance at 62–66, both drain loops use it at 576–594 and 669–676, `Drop` transfers `seen` and the deadline at 633–640, and the byte-limit test checks the exact remainder at 989–994.
- (g) `fixed` — `Counted::poll_next` leaves `ended` unset on `Some(Err(_))` at 473–477, so the response is marked `close` unless the announced length was already seen at 448–453; this is tested at 1029–1050.
- (h) `not fixed` — the byte-limit and places tests were strengthened, but F2, F3, and F4 remain.

## Checked and correct

- `room` cannot pass the byte limit in either drain loop: both loops guard on `seen < limits.bytes`, so `room` is at least one byte when used, and a zero-length successful read is therefore treated as end-of-stream rather than confused with a zero-sized allowance.
- The `end - known` subtraction in `Framing::feed` is safe by the stored-head invariant: a stored `Head` buffer has previously been scanned without finding a complete terminator, and searching from `known - 3` covers terminators straddling the new bytes.
- `Places::take` uses a compare-exchange loop, and the `Place` is released by drop on the normal, no-place, no-runtime, completed-drain, and spawned-task paths I traced.
- `poll_read` feeds only bytes added after `before`; `poll_write`, `poll_write_vectored`, `is_write_vectored`, and `poll_flush` delegate to the inner stream, and operations after hand-over return the `gone()` error.
- I found no panicking `unwrap`/`expect` or `unsafe` in the production part of `linger.rs`; chunk-size and content-length parsing use checked conversions, and the significant-digit rule matches the supplied hyper checked-arithmetic facts.
- The documented pipelining limitation and the documented “handler starts an answer while still reading” marking were not counted as defects.

## Could not check

- I could not run `cargo test`, a build, or the contract/golden harness, so test passage and compilation are unverified.
- I could not diff against `6224099d`; the earlier file and removed code are not in this worktree, so removals were assessed from the current file and the brief’s description.
- The hyper, httparse, and tokio sources are outside the worktree. I used only the dependency facts supplied in the brief; hyper behaviour beyond those facts, and whether tokio 1.54.1’s `TcpStream::poll_shutdown` can return `Pending`, are unverified. F1 is therefore stated conditionally.

## Verdict

Sign off with notes — claims (a)–(g) are fixed in the code and I found no production-reachable P1 or P2 in the worktree wiring, but the shutdown-state reset and weak tests in F1–F4 should be addressed.
