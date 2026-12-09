# Round 31: the full verification at `d9ab5bc3`, after the reviews of rounds 30 to 32 and the port-test fix

The goal of the branch is a pure Rust AI Intervention Agent that behaves as the Python original does. This round changes the Rust server where a refused upload is drained (`crates/ai-intervention-agent/src/web/linger.rs`, with the wiring in `tls.rs`, `pipeline.rs` and `mod.rs`), adds a contract scenario for it, and changes the wait in the port test (`service/spawn.rs`). It verifies `d9ab5bc3`, the head after three rounds of review. The reviews are named by the round in which they ran: round 30 read `6224099d`, round 31 read `edbe1f4c`, and round 32 read `197ed1b9`.

## What changed since round 29

Round 29 verified `47a7853d`. Five commits came after it:

- `6224099d` fix(web): keep a connection open until a refused upload is read, and say close
- `edbe1f4c` fix(web): bound the drain of a refused upload in time, and frame it as hyper does
- `3a59200c` test(service): wait for a released port, since a forked child can hold it
- `197ed1b9` fix(web): end the wait for a refused upload for good, and limit every line
- `d9ab5bc3` fix(web): refuse a head past its limit and a size with a leading space

Seven files in the product folders differ from round 29: `crates/ai-intervention-agent/src/service/spawn.rs`, `src/web/linger.rs`, `src/web/mod.rs`, `src/web/pipeline.rs`, `src/web/tls.rs`, and the contract scenario and golden `gap_transport_refused_upload.json`. Nothing else in `crates`, `src`, `contract`, `xtask`, `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `packaging` or `tools` differs.

## The script

`evidence/final/scripts/final-rerun31.sh.txt` is the script of round 30 (`final-rerun30b.sh.txt`) with one change of instrument. Stages Q00b, Q00c and Q00d expected the six files of `6224099d`. Since `3a59200c` there are seven, so they now expect the union of the files of those two commits, compared as before. The stage still proves that the set is exactly those files. Q16 still pins the pytest line of this tree.

## The chain of round 30 at `edbe1f4c` (failed)

The chain of round 30 ended with two unexpected stages out of 32, and `CHAIN_RC=2` (`round30/summary.txt`):

- Q06 (`cargo test --workspace --no-fail-fast`) exited with 101. One test failed: `service::spawn::tests::a_port_that_is_held_is_not_available`, at `spawn.rs:554`. The first probe after the listener was dropped found the port still in use. The library's test binary reported 694 passed and 1 failed. Across the workspace the run had 4,451 passed and 1 failed (`round30/Q06-test.txt`).
- Q21 (the warning scan) exited with 1, because the log of Q06 has `panicked at` lines. Q21 reports them correctly; they come from Q06.

The cause is a child process that keeps a copy of the listening socket. A child forked while the listener is open holds that socket until it execs, so the port stays bound for a moment after the drop. `fork-repro-output.txt` shows the window in three runs: while the child had not yet execed, `bind` on the released port returned `AddrInUse`; after the exec, `bind` succeeded. The program is `scripts/fork-repro-r31.rs.txt`. The commit message of `3a59200c` records that in the module's own runs, 110 of 300 failed when a process-starting test ran beside it, and none failed with those tests skipped.

The fix (`3a59200c`) changes only the test: the probe is tried again every 10 ms, at most 500 times. The product probe (`is_port_available`) is unchanged, and so are the two checks the test exists for: a held port is reported as not available, and the invalid port 70,000 is refused.

## The full verification of `d9ab5bc3`

32 stages ran from 00:28:30 to 00:47:59 (19 minutes 29 seconds). None had an unexpected exit code, and the chain exited with 0 (`round31/summary.txt`, `CHAIN_RC=0`). The tree was clean at the start and at the end.

| Stage | Result |
| --- | --- |
| Q00 to Q02 | Head `d9ab5bc3`, the five commits since round 29, tree clean. Seven product files differ from round 29, the expected list. `main` untouched: 83 changed paths, the patch of the text files and the 8 untracked sources equal the packed copies. No Python file under `src` or `crates` |
| Q03, Q04 to Q04d | `cargo fmt --all -- --check`; clippy with `-D warnings` for the host and for wasm32; rustdoc with `-D warnings` for both. All exit 0 |
| Q05 to Q05d | `cargo xtask build` (release binary 20,428,480 bytes, sha256 `d652f188…`, 1 min 35 s). Lottie scan: 2 files, 0 failed. Size gate: brotli total 418,803 bytes, budget 430,000. The three page files that the build writes into `crates/ai-intervention-agent/assets/wasm/` (git ignores the files in that folder) have the sha256 of round 28: app_bg.wasm `0b84f4ac…`, app.js `ee17081b…`, boot.js `a63f8b6e…` |
| Q06 | `cargo test --workspace --no-fail-fast`: 411 result blocks, 4,462 passed, 0 failed (507 s). Round 29 had 4,420 passed. The 42 added tests are all in `web/linger.rs`; no test was added or removed elsewhere |
| Q07 to Q09 | Contract replay on the release binary: 285 of 285. Coverage: 0 of 60 routes without a scenario (the same informational lines as round 29). `mcp-verify --slow` on the release binary: 122 of 122 |
| Q10 to Q10c | End-to-end: 13 of 13 (the xtask builds the debug binary for this stage). Python SDK client: every check holds. Bark key matrix: 0 secrets that the Rust program writes and the oracle does not |
| Q11, Q11b | `cargo audit` on the 452 locked dependencies, the database at commit `35cac1c50` (committed 2026-12-08 12:47:55 +01:00): exit 0. The control, the lock of `21960f85`, exits 1 and names RUSTSEC-2026-0649, -0650 and -0659. Yanked check: 442 of 442 ok, 0 yanked, 0 checksum differences |
| Q12 | macOS arm64 wheel built with `--locked` and installed in a new environment. Every smoke check holds: page 200, loader 200, `app_bg.wasm` 1,285,584 bytes; MCP initialize, tools/list, resources/read, the empty-message error, and a call answered with status 200 |
| Q14 | Cutover evidence: `check_evidence.py --all`, `files-check` and `stats`, all exit 0 |
| Q15 | CI tools: 22 commands, 0 failed |
| Q16 | Python suite: 6,475 passed, 3 skipped, 1,342 subtests passed (36.27 s). After the records were added, the same command gives 6,482 passed, 3 skipped, 1,342 subtests passed, because each of the seven new Markdown pages adds one case to `test_a_page_does_not_skip_a_heading_level` |
| Q17 | Pre-commit: 25 of 25 hooks passed |
| Q20 to Q22 | Audit links: 1,491 distinct backtick tokens, 0 problems (6 scratch paths not checked). Warning scan: no match. Tree clean at the end |

## Tests of this round

- `mutations.txt` (script `scripts/mutations-r31.sh.txt`) applies nine changes to `linger.rs`, one at a time, and runs the test that must catch each one. Every change made its test fail, and each file was restored and compared byte for byte:
  - M1: the hand-over keeps none of the bytes dropped before it (`seen` = 0). Test: `a_handed_over_wait_keeps_the_bytes_already_dropped`.
  - M2: the hand-over starts a new total from the hand-over. Test: `a_handed_over_wait_keeps_the_time_that_is_left`.
  - M3: the hand-over task ends at once (an expired deadline). Same test.
  - M4: vectored writes reach the stream as their first slice only. Test: `vectored_writes_reach_the_client`.
  - M5: the end of a drain does not set `wait_over`. Test: `a_shutdown_that_waits_does_not_start_the_wait_again`.
  - M6: a connection without a free place does not set `wait_over`. Test: `a_connection_without_a_place_does_not_take_one_later`.
  - M7: a size or trailer line has no length limit. Tests: `a_size_line_that_passes_the_limit_before_its_lf_is_refused` and `a_trailer_line_is_limited_wherever_its_lf_comes`.
  - M8: a head that ends past `MAX_HEAD` is followed. Test: `a_head_that_ends_past_the_limit_is_not_followed`.
  - M9: a chunk size may begin with white space (`trim_ascii`). Test: `a_chunk_size_with_a_leading_space_is_not_followed`.
- `stress-lib-r31.txt` (script `scripts/stress-lib-r31.sh.txt`) runs the whole library suite 110 times (10 runs, then 100) with `--test-threads=64`. Each run had 705 tests, and all 110 runs passed. These runs do not measure the failure rate: the commit message of `3a59200c` records 110 of 300 module runs failing before the fix, when a process-starting test ran beside it.
- `fork-repro-output.txt`: the three runs of the reproduction described above.

## The reviews of rounds 30 to 32

Six jobs, two reviewers. Every job exited with 0 and ran with `--readonly --isolated --no-subagents --timeout-min 60`, in a worktree at the commit it read. The first line of each log names the model (`GLM 5.3 Max` and `Muse Wonder Max`). The copies in `evidence/reviews/` are byte-identical to the workers' output, with one exception: in `round32-glm.md` two pipes in one table cell are written `\|`, so that the table renders as written, as was done in rounds 2 and 3 (the text is the same).

| Round | Commit read | Reviewer | Job time | Verdict | Findings |
| --- | --- | --- | --- | --- | --- |
| 30 | `6224099d` | GLM 5.3 | 2,288 s | Sign off with notes | 10: 8 P3, 2 nit |
| 30 | `6224099d` | Muse Wonder 1.0 | 715 s | Do not sign off | 10: 1 P1, 2 P2, 7 P3 |
| 31 | `edbe1f4c` | GLM 5.3 | 1,169 s | Sign off with notes | 5: 3 P3, 2 nit |
| 31 | `edbe1f4c` | Muse Wonder 1.0 | 764 s | Sign off with notes | 5: 4 P3, 1 nit |
| 32 | `197ed1b9` | GLM 5.3 | 2,686 s | Sign off with notes | 3: 2 P3, 1 nit |
| 32 | `197ed1b9` | Muse Wonder 1.0 | 474 s | Sign off with notes | 3: 2 P3, 1 nit |

**Round 30, in `edbe1f4c`.** Of the 20 findings, 13 were fixed, one was fixed in part, five are documented limits, and one nit was not changed.

- Fixed: GLM F1 and Muse F-04, the four ways a head can end (LF LF, LF CRLF, CRLF LF, CRLF CRLF). GLM F2 and Muse F-01: the drain has a total time, `TOTAL` = 600 s, as well as the idle gap. GLM had called the idle gap a limit by design, and it noted that the wall-clock hold was effectively unbounded. GLM F6 and Muse F-02: a chunked body with `Expect: 100-continue` is owed from its head. Muse F-03: the last `Transfer-Encoding` line decides the framing. GLM F4 and Muse F-07: an error in the body stream is not the end of the body. GLM F7 and Muse F-10: the tests that pinned nothing now check the consumed bytes and the state. GLM F10 and Muse F-06: a read is capped at the bytes left under `LIMIT`, and a hand-over carries the bytes already dropped.
- Fixed in part: Muse F-05. The chunk size counts significant digits, and leading zeros are not counted. The Content-Length forms it names (`+5`, a value past `u64`) were not changed; they close at once, which is the safe direction.
- Documented limits: GLM F3 (a handler that answers while it still reads the body is marked `Connection: close`); GLM F5 and Muse F-08 (a pipelined request behind a refused one is not answered); GLM F8 and Muse F-09 (the contract harness ignores `connection`, so the golden cannot pin it).
- Not changed: GLM F9, a nit on `is_write_vectored` after the hand-over. The production function has the same body at `6224099d` and at `d9ab5bc3`.

**Round 31, in `197ed1b9`.** Nine of the ten findings were fixed, and one was accepted.

- Fixed: GLM F1 and Muse F1: a wait starts once and ends for good (`wait_over`), so a restarted count and deadline cannot start a second wait. GLM F2 and Muse F3: the vectored test checks that all four bytes are written in one vectored call. GLM F3 and Muse F4: the dropped-connection test uses a 4 KiB pipe, and the hand-over tests pin the bytes and the time that are left. Muse F2: the LF LF test asserts that a body is owed. Muse F5: a size or trailer line is refused past 1024 bytes, whether its LF comes in the same read or in a later one. GLM F4: the chunk size no longer counts significant digits.
- Accepted: GLM F5, a nit. A request the framing cannot follow closes at once, so the answer already written can be lost to the reset. This includes `Transfer-Encoding: chunked, gzip`, which hyper answers with 400. The reviewer called it a conscious trade-off, and it stays as it is.

**Round 32, in `d9ab5bc3`.** All six notes were fixed. None was P1 or P2.

- GLM R1: the trailer and size tests cover a line whose LF comes later. GLM R2: a head whose end lies past `MAX_HEAD` is refused, so the code matches its comment. GLM R3: a chunk size takes white space only after its digits, as hyper reads it, so `" 3"` is refused. Muse R1: the hand-over test checks the wait at nine seconds, before its deadline. Muse R2: a test covers a connection with no free place that finds one later. Muse R3: the comment of the port probe says what its loop bounds.
- Five of the six are caught by a mutation above: M7 covers GLM R1, M8 covers GLM R2, M9 covers GLM R3, M2 and M3 (both caught by the hand-over test) cover Muse R1, and M6 covers Muse R2. Muse R3 is a comment. Nobody read `d9ab5bc3`.

## The browser smoke of this round

`evidence/final/scripts/browser-r31.sh.txt` is the script of round 28 (`browser-r28.sh.txt`) with the paths of this round. It runs the seven browser scripts (`s1_foundation`, `s1b_server`, `s2_live`, `s4_submit`, `s5_composer`, `s10_theme`, `s11_story`) in Chromium, WebKit and Firefox, one engine after another, against the release binary of stage Q05 (sha256 `d652f188…`), with the oracle at `a1ce4af2`. It started at 00:51:40, after the chain, the mutation runs and both stress runs had ended, and it ended at 01:47:53. The tree was clean before the run and after it (`browser-smoke/header.txt`, `browser-smoke/progress.txt`). Each engine took about 19 minutes: Chromium 1,115 s, WebKit 1,136 s, Firefox 1,121 s.

Every script passed in every engine. The counts equal those of round 28 in all 21 results:

| Script | Chromium | WebKit | Firefox |
| --- | --- | --- | --- |
| `s1_foundation` | 67/67 | 67/67 | 67/67 |
| `s1b_server` | 85/85 | 85/85 | 85/85 |
| `s2_live` | 45/45 | 45/45 | 45/45 |
| `s4_submit` | 168/168 | 164/164 | 164/164 |
| `s5_composer` | 385/385 | 380/380 | 380/380 |
| `s10_theme` | 178/178 | 178/178 | 178/178 |
| `s11_story` | 77/77 | 77/77 | 77/77 |

Each script reports 0 errors, 0 warnings and 0 page errors that no check allowed (the console check K-02). The number of console lines that a check allowed differs from round 28 in three scripts: Chromium `s2_live` from 91 to 89, Firefox `s2_live` from 56 to 57, and WebKit `s10_theme` from 23 to 29. The kinds of message are the same, and each is named by the check that allows it, so only the counts move with how often the expected messages happen. In WebKit `s10_theme`, the 429 answers of the rate-limited `/api/get-feedback-prompts` route went from 21 to 27. In Chromium `s2_live`, there was one 502 and one 401 answer on `/api/tasks` fewer. In Firefox `s2_live`, the line that says the event stream ended appeared once more. The logs are in `browser-smoke/<engine>/`.

## What this round does not show

- The chain of this round ran on macOS only. Linux and Windows runs at `d9ab5bc3` came after it, in containers: the Linux tests and clippy, and the Windows check and clippy. Their results are in `evidence/final/cross-platform31/`. Those runs used the committed Mac-built page files; a page built in a container has other bytes, because the host triple is part of the build (`evidence/final/page-host31/`). No GitHub runner has run this code.
- No reviewer read `d9ab5bc3`. The round-32 changes are small, tested and mutation-checked, but not reviewed.
- `TOTAL` (600 seconds) is a proposal. Nothing in this round measures it against a real client, and the trickle test uses its own limits.
- Four limits are accepted, not fixed (item 20 in `docs/rust-rewrite/audit.md`): a pipelined request behind a refused one is not answered; a handler that answers while it still reads a body is marked `Connection: close` (no handler does this now); the contract harness ignores the `connection` header; `Transfer-Encoding: chunked, gzip` closes at once.
- The golden `contract/golden/gap_transport_refused_upload.json` says `"recorded_with": "python oracle @ 1e78d406"`, and the oracle tag is `a1ce4af2`. `git rev-list --count 1e78d406..a1ce4af2 -- src/ai_intervention_agent` is 0, so the Python product is the same at both commits. The golden was not recorded again.
- The cold build of round 28 was not repeated. The three page files are byte-identical to round 28, and the release binary was built in this tree.

## Files

- `round30/`: the stage logs of the chain at `edbe1f4c` (failed), with `summary.txt`.
- `round31/`: the stage logs of the chain at `d9ab5bc3`, with `summary.txt` and `chain-rc.txt`. Of the 38 files in the chain's output folder, 37 are byte-identical here. `Q06-test.txt` is the exception: the pre-commit hook `end-of-file-fixer` removed its last blank line when the records were staged (decision 324). The copy is 415,912 bytes and the chain's output 415,913 bytes.
- `browser-smoke/`: the summaries of the three browser runs, `header.txt`, `progress.txt`, and the logs of each engine.
- `mutations.txt`, `stress-lib-r31.txt` and `fork-repro-output.txt` in this folder.
- `evidence/final/scripts/`: `final-rerun30b.sh.txt`, `final-rerun31.sh.txt`, `browser-r31.sh.txt`, `mutations-r31.sh.txt`, `stress-lib-r31.sh.txt`, `fork-repro-r31.rs.txt` and `links-r30.py.txt`.
- `evidence/reviews/round30-glm.md`, `round30-muse.md`, `round31-glm.md`, `round31-muse.md`, `round32-glm.md` and `round32-muse.md`.
- `evidence/reviews/jobs/`: for each of the six jobs, the brief (`*-brief.txt`), the run script (`*-run.sh.txt`: its command lines, without the shebang line, which the first line of each file says), the launcher's log (`*-log.txt`) and the exit code (`*-exit.txt`). Every log starts with the model line, and every exit code is 0.

## Attention

- The owner signed off through `ai-intervention-agent` on the final report. The rewrite goal is closed.
- The toolchain pin (`1.100.1` vs restore `1.94.0`) remains a separate owner decision. It is not audit list item 1; that sign-off item is closed. The maintainer brief recommends keeping `1.100.1` without changing the pin yet (`evidence/final/completion-audit-20261209/q1-toolchain-brief.md`).
- At the time the pre-sign-off report was written, HEAD was `4dc02f57`; it was docs-only, and the native Linux arm64 checks still pass. Later docs-only commits only update records.
