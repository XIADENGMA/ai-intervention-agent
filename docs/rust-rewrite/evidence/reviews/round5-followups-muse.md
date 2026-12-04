verdict: ok with notes

Read-only review. I did not run code. All findings are from reading, except Issue 2, which is suspected from the code sequence and was not observed.

## Issues

1. **`retract_limit` tests do not pin `base < 100 ms`** — severity: nit; confidence: 95%; checked by reading. `crates/ai-intervention-agent/src/notify/providers/bark.rs:938-958` uses bases of 10 s and 3 s only. A wrong version that applies the floor after the cap, `max(min(base, requested), 100 ms)`, passes all four tests but differs when `base < 100 ms`. This cannot happen through the only caller: `timeout_seconds` makes the base at least 1 s (`bark.rs:284-286`, `bark.rs:495-497`). Fix: add a case with `base = 50 ms`, expecting `50 ms` for `Some(0 ms)` and for `None`, or state the `base >= 100 ms` precondition in the test.
2. **The new ports child test can fail once from an outside take-over after the listener drops** — severity: low; confidence: 70%; suspected only. `crates/ai-intervention-agent/tests/ports_check.rs:146-160` retries only when binding the listener fails. After `drop(listener)`, another process can take the TCP or UDP number before `hold(port)`, making `hold` correctly return `false` and the test fail although the helper is right. The chance is small. Fix: retry the whole bind/hold/drop/hold sequence a bounded number of times and fail only if every attempt fails; a helper that never frees the number still fails every attempt.
3. **Two stated details of the refused-close test are not pinned** — severity: nit; confidence: 90%; checked by reading. `crates/ai-intervention-agent/tests/mcp_exit_path.rs:190-194` asserts only that one task stays listed, not that it is `second`. Also, the test never sets the global close status, so it does not pin that `answer_close_of` wins over `answer_close_with` (`crates/ai-intervention-agent/tests/fake_web_ui/mod.rs:230-232`). Fix: assert the remaining snapshot id is `second`, and set `answer_close_with(200)` before `answer_close_of("second", 500)` in the test.
4. **Stale comment counts the child tests** — severity: nit; confidence: 100%; checked by reading. `crates/ai-intervention-agent/tests/ports_check.rs:19` still says a child runs “one of the two tests”, but there are now three child-run tests (`CHILD_BIND`, `CHILD_HOLD`, `CHILD_LISTENER`). Fix: change “two” to “three”.

## Checked and found correct

### A. `bark.rs`

`retract_limit` is the same function as the replaced lines and as the Python form. Old and new both compute `base` when `requested` is `None`, and `min(base, max(requested, 100 ms))` when it is `Some` (`bark.rs:291-295`, call site `bark.rs:495-497`). With the caller’s `base >= 1 s`: `0` or any value below 100 ms gives 100 ms; 100 ms gives 100 ms; a value between the floor and `base` is kept; `base` and above give `base`. No caller can make old and new differ, because the new function is called with the same `base` and `timeout` values at the same site. `retract_limit` itself cannot panic for any `Duration`: it only uses `min`/`max`, with no arithmetic.

The named mutants are caught: a 50 ms floor by `bark.rs:929-931` and `bark.rs:938-948`; no floor by `bark.rs:938-948`; a floor but no cap by the 60 s case at `bark.rs:950-958`; `requested` ignored by `bark.rs:938-958`; swapped `max`/`min` by the below-floor and 101 ms cases at `bark.rs:938-958`. Only the unreachable `base < 100 ms` domain in Issue 1 is unpinned.

### B. `e2e_stories.rs`

The product writes `task.notified` only after a 200 reply whose body has been read. `WebClient::create_task` returns only after `post_json` has sent and read the reply (`crates/ai-intervention-agent/src/mcp/web_client.rs:279-295`). Transport errors and non-200 replies return before the line (`crates/ai-intervention-agent/src/mcp/feedback.rs:967-1002`); the line is written at `feedback.rs:1004-1010`.

The wait cannot match another task or an earlier line in practice. The story makes one call in one `Mcp` process (`crates/ai-intervention-agent/tests/e2e_stories.rs:442-446`), the id contains a fresh UUID (`crates/ai-intervention-agent/src/mcp/taskid.rs:94-98`), and `mcp.log_text()` reads that process’s own `<name>.log` file (`crates/ai-intervention-agent/tests/e2e_support/mod.rs:751-760`, `crates/ai-intervention-agent/tests/e2e_support/mod.rs:907-913`).

The story still proves its name: after the kill it requires a second Web UI pid, the same task id, the “restored 1 unfinished tasks” line, lease renewal, an answer, and the restart message (`e2e_stories.rs:481-517`). Remaining flake risk is the usual real-process timing risk under load, plus the small gap between the notified line and entering the wait loop; that gap is safe, because the call then starts polling and revives the dead Web UI. No issue found here.

### C. Ports

The child test is sound for the promised case. `child_passes` runs the exact test single-threaded and requires both success and “1 passed” (`ports_check.rs:32-40`), and the child binds a listener on a helper-range number, requires `hold` to refuse it, drops it, and requires `hold` to accept it (`ports_check.rs:138-163`). A `hold` that ignores the listener fails the first assertion; a `hold` that always refuses fails the second.

The bounded waits cannot hide a helper that never lets a number go. `nobody_listens_soon` returns `false` after 2 s and the caller asserts on it (`ports_check.rs:82-107`). `child_passes_soon` returns `false` after 3 s between child runs and the caller asserts on it (`ports_check.rs:109-123`, `ports_check.rs:166-181`). They hide only a delay up to the bound, as intended.

`dead_port` no longer overlaps the helper. It draws `10000 + seed % 10000`, i.e. 10000–19999 (`crates/ai-intervention-agent/tests/service_support/mod.rs:223-233`), while the helper draws 20000–29999 (`crates/ai-intervention-agent/tests/ports/mod.rs:43-45`, `crates/ai-intervention-agent/tests/ports/mod.rs:89-101`).

The `gap_mcp_token.rs` change is right for the race it addresses: it replaces a dropped `TcpListener` probe with `ports::free_port()` (`crates/ai-intervention-agent/tests/gap_mcp_token.rs:530-541`), so no dropped TCP listener can be inherited by a child; the held UDP number does not block the Web UI’s TCP bind.

### D. Exit path

The 550 ms lower bound is safe against load in this rig. The budget is 600 ms, `second` is delayed 850 ms (`crates/ai-intervention-agent/tests/mcp_exit_path.rs:240-261`), and the product gives each close only the time left to the same deadline (`feedback.rs:1293-1303`). Time spent on `first` reduces `second`’s limit by the same amount, so the timeout still ends at the deadline; later retraction and lease work only add time.

The new test proves its name. The product continues after an `Ok` non-200 close and breaks only when no time is left (`feedback.rs:1295-1319`). If it stopped at `second`, the recorded closes would stop at `["first", "second"]` and `crates/ai-intervention-agent/tests/mcp_exit_path.rs:188-189` would fail. It also checks all retractions and that the last journal event is the lease release (`mcp_exit_path.rs:195-207`). `answer_close_of` is correct: it stores a per-task status (`crates/ai-intervention-agent/tests/fake_web_ui/mod.rs:152-155`) and the handler prefers it over the global status (`fake_web_ui/mod.rs:230-232`), subject to Issue 3.

### E. Bark wire vectors

`TIGHT_CASES` is keyed correctly: the entry is `("retract", "delete-time-limit-below-the-floor")` (`crates/ai-intervention-agent/tests/vectors_notify_bark_wire.rs:44`) and the group is run as `replay_group("retract", …)` (`vectors_notify_bark_wire.rs:682-684`). The guard filters by the current group and asserts the named case exists in that group’s recording (`vectors_notify_bark_wire.rs:570-580`), so a rename in the recording, or a wrong name in `TIGHT_CASES`, fails the test.

`"runs": tries` is safe. `Replay::check` compares only `got` with `want`; `input` is used only in the failure message (`crates/aiia-contract/src/vectors.rs:85-96`). It need not equal anything recorded.
