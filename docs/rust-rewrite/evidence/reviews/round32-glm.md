# Review of 197ed1b9 by GLM 5.3

Read `linger.rs` in full, the changed test in `spawn.rs`, and the call sites (`tls.rs`, `pipeline.rs`). Line numbers below are from the files as they stand in the worktree.

| ID | Severity | Where | Claim | Evidence |
|---|---|---|---|---|
| R1 | P3 | `linger.rs` 952-964 | `a_trailer_line_is_limited_wherever_its_lf_comes` feeds the over-long trailer line in one piece only, so its name ("wherever its LF comes") overstates its coverage. The split-arrival case is exercised only for size lines (944-948), and no test at all feeds a line that crosses `MAX_LINE` *before* any LF arrives — the other branch `take_line` was fixed for. The test is not vacuous (a same-read-only check, the exact F5 bug, is still caught: the too-long line would be followed and `owes_body()` would stay true), but neither new line test matches its name completely. | 953-959: `let mut trailer = vec![b'X'; MAX_LINE]; trailer.extend_from_slice(b"\r\n"); let bytes = [&b"...\r\n0\r\n"[..], &trailer[..]].concat();` — a single `framed(&bytes)` call, no piecewise feed. |
| R2 | P3 | `linger.rs` 68, 209-214 | `MAX_HEAD` is enforced only while the head end has *not* arrived. A head whose blank line lands in the same feed that carries the accumulated head past 64 KiB takes the `Some(end)` branch and is followed regardless of size, contradicting the comment "A longer head is not followed" (line 68) — the same split-dependence as the fixed F5, but for heads. The exposure is bounded (the head can overshoot `MAX_HEAD` by at most one read, since 214 abandons it on the next read without an end, and the `Vec` is dropped once parsed), and per the brief's change list this is pre-existing, not introduced by this pair; I could not diff to confirm. | 210-214: `Some(end) => { bytes = &bytes[end - known..]; after_head(&head[..end]) }` … `None if head.len() > MAX_HEAD => return,` |
| R3 | nit | `linger.rs` 306-308 | `chunk_size` trims ASCII whitespace around the size, so a size line such as `" 3\r\n"` (or `"3\r\r\n"`) is followed although hyper's decoder — hex digits only, per the given facts — refuses it. The effect is only that a drain may keep reading a body hyper considers malformed, bounded by `IDLE`/`LIMIT`/`TOTAL`, and the client still gets its answer. Likely pre-existing (F6 describes the old function as identical apart from the digit count); could not diff. | 306: `let digits = line.split(\|b\| *b == b';').next()?.trim_ascii();` |

No P1 or P2 was found.

## Earlier claims

- **F1: fixed.** `poll_shutdown` starts a wait only when `!wait_over` (564), sets `wait_over` when no place is free (575) and at every drain end (615-616), and `Drop` returns at once when it is set (638). Under a restart, `a_shutdown_that_waits_does_not_start_the_wait_again` would read a second 4096 and fail `assert_eq!(rest.len(), 60_000 - 4096)` (1382); `a_connection_whose_wait_is_over_does_not_wait_again_on_drop` fails at 1409 because a restart takes a place synchronously in `Drop`.
- **F2: fixed.** The test wraps the stream in `Probe`, whose `poll_write_vectored` joins all slices and counts one call (787-791), and asserts `written == 4` (1514) and `vectored == 1` (1515-1519); a first-slice-only or non-vectored write fails one of them.
- **F3: fixed.** The dropped-connection test uses `duplex(4 * 1024)` (1333) so the 20,000-byte `write_all` (1341-1344) completes only as the task reads; the hand-over limits are now pinned: `read == head.len() + 4096` (1446-1450) catches a fresh `seen`, and the paused-clock test ends at the original ten-second deadline, not sixteen (1470, 1475, 1479).
- **F4: fixed.** `a_head_that_ends_in_lf_lf_is_read` asserts `owes_body()` immediately after the LF-LF head (899-903); an unrecognised head owes nothing (194-196), so the intermediate assertion fails — the test is no longer vacuous.
- **F5: fixed.** `take_line` checks `line.len() <= MAX_LINE` (324) after the extend, on the LF-in-same-read branch (319) and the no-LF branch (320) alike; the CR is part of `line` (322). Both callers return `Step::Broken` (351-352, 364-365), leaving the framing `Unknown` (203, 234).
- **F6: fixed.** No digit count remains (305-311); the hex-digit guard (307-308) refuses a leading `+` (which `from_str_radix` alone would accept) and non-hex, and `from_str_radix` (310) refuses every ≥17-significant-hex-digit value (minimum 2⁶⁴ > `u64::MAX`) while accepting 16 (exactly `u64::MAX`) and leading zeros — equivalent to the old check for every input, and matching hyper's checked arithmetic per the given facts.

Key evidence for the F1 fix:

564:575:crates/ai-intervention-agent/src/web/linger.rs
        if this.closing.is_none() && !this.wait_over && this.framing.owes_body() {
            ...
                // With no place free, the connection closes at once, as it did before.
                None => this.wait_over = true,
            }
        }

612:616:crates/ai-intervention-agent/src/web/linger.rs
            // The loop has ended: the body was read, a limit was reached, or the client went. A
            // body that is still owed is not waited for again.
            this.closing = None;
            this.wait_over = true;
        }

## Checked and correct

- **`wait_over` completeness (Q1).** The only two places a wait can start are `poll_shutdown`'s guard (564) and `Drop`'s hand-over (649-660); both are behind `wait_over` (564, 638). It is set only at a no-place (575) or a drain end (615-616), never while a drain is pending (the `Poll::Pending` return at 599 keeps `closing`, so a mid-drain `Drop` still hands over — `wait_over` is false there; covered by tests at 1413 and 1453). A drain that ends on `IDLE`/`TOTAL`/`LIMIT`/EOF/error leaves the wait permanently over, which is the documented limit behaviour; I found no path that sets it too early.
- **Q1 scenarios.** A pipelined second request is followed only inside the same wait (the loop re-checks `owes_body()` after every `feed`, 583); when the loop exits at a head boundary the wait never restarts — the documented pipelining limit. A connection with no place closes at once (575); with the shipped `TcpStream` (`Lingering::new` in `tls.rs` 129) this is byte-identical to before, since its `poll_shutdown` is ready and sets `closed` (623). For a pending-shutdown stream, `Drop` no longer retries for a place — the never-restart rule, documented on the field (391-393).
- **`take_line` (Q2).** The length rule is split-independent; exactly `MAX_LINE` bytes is accepted and one more refused (927-949), matching the comment (313-315) and `MAX_LINE` (71-72) with no off-by-one. `Step::Broken` leaves `State::Unknown`, `owes_body()` false (194-196), so the connection closes at once — the documented F7 trade-off.
- **`chunk_size` (Q3).** Leading zeros parse without overflow ("000…003" → 3, test 909-916); `;` extensions split correctly ("3;ext=1", test 966-969); a leading `;`, an empty line, and non-hex are refused (306-308).
- **`Probe` (Q4).** All trait methods delegate correctly: `poll_read` counts only newly filled bytes (762-768); `poll_write_vectored` joins all slices and reports one call, and partial joined writes are safe because `write_vectored` re-polls with the remaining slices (787-791); `is_write_vectored` is true (794-795); `poll_shutdown` pends exactly once and clears itself (804-808).
- **Q5.** Every new or changed test was traced against its named bug; none would still pass if that behaviour were broken. The one coverage gap is R1.
- **`spawn.rs` (Q6).** The held-port check (552) runs before the drop and is unchanged; the retry (557-564) is bounded at 500 probes × 10 ms and ends in `assert!(freed)` (565), so a probe that never reports the released port still fails after ~5 s instead of passing. A probe that wrongly reported a held port free would fail at 552; the invalid-port check (566) is kept. The production probe (`is_port_available`/`bind_once`, 249-280) stays single-shot, so the retry is test-only. The fork explanation is plausible from the code (`OsSpawner::spawn` forks, 326-336; tests run as parallel threads in one process).
- **Q7.** No `unwrap`, `expect`, `unsafe`, `panic!` or `assert!` in non-test `linger.rs` (lines 1-701): a grep for panicking constructs first matches line 816, inside `mod tests` (703). Arithmetic is saturating/`min`-bounded (64-65, 583, 590, 687-688). Slice/index safety verified, including `&bytes[end - known..]` (211): a head-end match wholly inside already-seen bytes is impossible, because every LF position is examined in the feed where it arrives and re-examined within the 3-byte overlap while its follower can still arrive, so a new match always has `end ≥ known + 1`.
- **Q8.** Nothing the pair broke. The two semantic changes (never restart; no-place never retries on `Drop`) are the F1 fix, documented at 391-393, and are observably identical for the shipped `TcpStream`. `chunk_size` is input-equivalent (F6); `take_line`'s new mid-line refusal only stops following earlier, the F7-documented outcome. The `Place` moves to the task without a release/re-take dip (649-660, asserted at 1437 and 1472) and the task releases it (699).
- The hyper facts given in the brief were matched against the code: last `Transfer-Encoding` line decides (277-281), last coding within the line decides, non-chunked last coding → `Unknown` (287-289); LF LF, LF CRLF, CRLF LF, CRLF CRLF head ends (240-247, httparse fact).

## Could not check

- Tests, clippy, rustfmt and the contract harness: read-only tools; all test-effectiveness claims are reasoned from the code, not executed.
- `git diff` against `edbe1f4c`/`3a59200c`: no git access. The change list comes from the brief, so "nothing else changed" is unverified, and the "pre-existing" tags in R2/R3 are inferences from that list and from the F6 description, not from a diff.
- hyper 1.13.0, httparse 1.10.1 and tokio sources outside the worktree: TE-line precedence, chunk-size arithmetic and head-end CR/LF rules were matched against the brief's stated facts, not the sources. Hyper's own request-head buffer cap (which bounds how far R2's overshoot can grow in practice) is unknown here. Tokio is pinned only as "1" (root `Cargo.toml` 63), so `Sleep::deadline`, `advance` and auto-advance semantics were reasoned generically.
- The author's fork-race scratch program: not in the worktree; judged plausible from the code only.

## Verdict

**Sign off with notes.** All six earlier findings (F1-F6) are correctly fixed with tests that genuinely discriminate, and the three findings above are a weakly-covered test name, a comment that overstates `MAX_HEAD`, and a small bounded parser divergence — none client-visible, and per the change list none introduced by this pair.
