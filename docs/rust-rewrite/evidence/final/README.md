# Raw logs of the final verification

[`../../audit.md`](../../audit.md) quotes these files. The audit quotes whole lines from them, unchanged, and names the file in the title line of each block. The files here are the full text.

## Folders

| Folder | Commit | What it holds |
| --- | --- | --- |
| `round1/` | `5458cd2d` | The first full run on the Mac: main untouched, no Python files, fmt, clippy, build, tests, contract and MCP verification, end-to-end stories, the Python SDK client, the browser scripts, the K matrix, vscode-connect, the cutover evidence, pytest, pre-commit, the links check, five reruns of the flaky tests. `summary.txt` lists each step with its exit code and time. Some browser checks failed. The audit says which and why. |
| `round2/` | `6999fd1e` | Reruns of what failed in round 1: browser scripts s1, s4, s5, s7, s10, the WebKit K matrix, vscode-connect. |
| `round3/` | `2dfdf99a` | Reruns of browser scripts s7 and s10 in both browsers, and vscode-connect, after the last test-bench fixes. |
| `linux-run1/` | `2dfdf99a` | The first Linux run (container `rust:1.94.0-trixie` as base image, toolchain 1.100.1, user `runner`, 6 CPUs). Two stages failed: `06-test` (two timing tests of `gap_mcp_wait`) and `08-mcp-verify` (one scenario, a 20 second wait). The logs are kept as they are. |
| `linux/` | `0c0d0dc4` | The second Linux run, on the commit with the two test-bench fixes. All 12 stages exit 0. |
| `linux-run3/` | `5b180c5e` | The third Linux run, on the first fix of finding B1 (the in-flight record of the notifications). One stage failed: `06-test`, with two tests: the structure test `config_atomic_write` (the first fix had its own copy of the write sequence) and the timing test `service_real` (a race between the fake Web UI and the lease keeper, in the test and not in the product). The other 11 stages exit 0. The logs are kept as they are. |
| `linux-run4/` | `122e8464` | The fourth Linux run, on the commit that reworks the fix (it calls the shared write function) and fixes the timing test. All 12 stages exit 0. |
| `round4/` | `7aa7447a` | The fourth Mac round, after the changes of product code in `inflight.rs`: main untouched, no Python files, fmt, clippy, build, the lottie scan, tests, contract and MCP verification with the release binary, coverage, end-to-end stories, the Python SDK client, the targets of the review of the data layer, the browser scripts s1, s7 and s10 in both engines, vscode-connect, the cutover evidence, pytest, pre-commit, the links check. The browser scripts s2 to s6, s8, s9 and the K matrix are not run again: finding B1 changed no page, no WASM, no HTTP route and no contract file. |
| `linux-run5/` | `ddf6e12b` | The fifth Linux run, on the commit that fixes the port helpers of the tests. One stage failed: `06-test`, with one test: the close budget test of `mcp_exit_path`, which left the code 100 ms of room (the product was right). The other 11 stages exit 0. The logs are kept as they are. |
| `linux-run6/` | `47dba593` | The sixth Linux run, on the commit with the two timing fixes. One stage failed: `06-test`, with one test: the restart story of `e2e_stories`, which killed the Web UI before the call waited (the product was right; `../test-e2e-restart-race.txt`). The other 11 stages exit 0. The logs are kept as they are. |
| `linux-run7/` | `1e457d02` | The seventh Linux run, on the last commit of code. All 12 stages exit 0. |
| `loaded-pass-1/`, `loaded-pass-2/` | `ddf6e12b`, `47dba593` | One pass of `cargo test --workspace --no-fail-fast` each, in a container with 3 CPUs and 3 busy loops. The first one found the second thin timing margin (the Bark floor case); the second one on the fix commit has no failed test. `../test-timing-margins.txt` quotes them. |
| `round5/` | `ddf6e12b` | The fifth Mac round, a partial one: main untouched, no Python files, fmt, clippy, build, tests, the port helper checks, contract and MCP verification with the release binary, coverage, end-to-end stories, the Python SDK client, the cutover evidence, pytest, pre-commit, the links check. All stages exit 0. The browser scripts and vscode-connect were not run again: only files under `tests/` differ from round 4, and stage `Q00-state` lists them. |
| `round6/` | `f0d20b3c` | The sixth Mac round, a partial one, on a commit that differs from the last code commit (`1e457d02`) in docs only: the same stages as round 5, plus the timing tests. Only `bark.rs` and files under `tests/` differ from round 4 (stage `Q00-state` lists them). |
| `e2e-restart-race/` | | The whole output of the two natural failures of the restart story of `e2e_stories` before the fix, from a run of 8 copies at once beside 16 busy loops. `../test-e2e-restart-race.txt` cites them. |
| `scripts/` | | The scripts that produced the logs, and the helpers that wrote the audit. They have the suffix `.txt` so that nothing runs by accident. In each copy the first line `#!...` is turned into a comment that starts with `# original first line:`, because the repository's hook `check-shebang-scripts-are-executable` refuses a shebang in a file that is not executable. To run one, copy it, drop the suffix, put the original first line back, and read it first: the paths in it are the paths of the machine that ran it. |

The audit was filled from these logs by `scripts/audit-fill.py.txt` and `audit-manual.py.txt`, and its counts were refreshed by `audit-apply-counts.py.txt`. After the review of area E it was edited by hand in a few places (the decision rows `decisions.tsv:144` and `:145` say where). The blocks of the third to seventh Linux runs and of the fourth to sixth Mac rounds were written by `scripts/audit-round6-blocks.py.txt` from the logs here (`scripts/copy-linux-logs.py.txt` copied the Linux logs; `audit-round4-blocks.py.txt` is the earlier version). The text about these runs was edited into the audit by `scripts/audit-round6-edit.py.txt`, which reads the numbers from the logs and stops when a run is not what the text says. After the review of the data layer, a few places of the audit were edited by hand (the decision rows `decisions.tsv:146` to `:149` say where).

Between the first and the second Linux run, product code did not change. Only four test and test-bench files changed (`crates/ai-intervention-agent/tests/gap_mcp_support/mod.rs`, `crates/ai-intervention-agent/tests/gap_mcp_wait.rs`, `crates/aiia-contract/src/mcp/run.rs`, `crates/aiia-contract/src/mcp/scenario.rs`). The audit has the command that proves it.

Between the second and the third Linux run, one file of product code changed: `crates/ai-intervention-agent/src/notify/inflight.rs` (finding B1 of the review of the data layer). Between the third and the fourth Linux run, the same file changed again (it calls the shared write function) and two tests changed (`crates/ai-intervention-agent/tests/config_atomic_write.rs`, `crates/ai-intervention-agent/tests/service_real.rs`). Two test files are new in that span: `notify_inflight_writers.rs` and `config_toml_value_limits.rs`. The audit lists them in the row "取证提交".

After the fourth Mac round, no file of the page, the WASM, the contract or the HTTP routes changed. Two product files differ from `5458cd2d`, the commit of round 1: `notify/inflight.rs` (finding B1) and `notify/providers/bark.rs` (the 100 ms floor of a retraction moved into one function with unit tests, the results being the same for every input). Everything else that changed is under `tests/` or in the contract test bench. The audit lists the files in the row "取证提交". The commits after `1e457d02` change docs and evidence only.

## Cuts

- In the `06-test` logs, the lines `test <name> ... ok` are removed. There is one such line for each passing test (4,387 in the second Linux run, 4,390 in the third, 4,392 in the fourth, 4,406 in the seventh), and they made the files 4 times as large. The lines `test result:` stay, and the counts in the audit are the sums of those lines. A failing test keeps its lines.
- The audit's blocks show the start and the end of long logs and mark the cut with `…`. Nothing in the files here was edited by hand. The repository's pre-commit hooks removed blank lines at the end of some files and trailing spaces in a few lines (`round1/17-browser-k-matrix-control.txt` and others). They changed nothing else.

## How to repeat

On the Mac, from the root of the branch (the oracle needs `AIIA_ORACLE_ROOT` and `AIIA_ORACLE_PYTHON`, see the audit):

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo xtask build
cargo test --workspace --no-fail-fast
cargo xtask contract verify
cargo xtask contract mcp-verify
cargo xtask contract mcp-verify --slow
cargo xtask contract coverage
cargo xtask e2e
```

On Linux, `scripts/linux-run.sh.txt` archives one commit and runs the stages of `scripts/linux-stages.sh.txt` in a container. `scripts/final-verify.sh.txt`, `final-rerun.sh.txt`, `final-rerun3.sh.txt`, `final-rerun4.sh.txt`, `final-rerun5.sh.txt` and `final-rerun6.sh.txt` are the six Mac rounds. `scripts/linux-loop.sh.txt` and `linux-verify-loop.sh.txt` repeat one test or one verification many times, which is how the two flaky tests of the first Linux run were reproduced and then shown fixed (`../linux-flake-cadence.txt`, `../mcp-wait-gap.txt`). `scripts/linux-loop-service.sh.txt` repeats the lease test of the third Linux run on a loaded container. `scripts/review3-b-triage.sh.txt`, `review3-b-repro.py.txt` and `final-lease-race.sh.txt` made the evidence files `../review3-b-data-triage.txt` and `../final-lease-test-race.txt`. The port race (`../test-port-race.txt`) came from `scripts/port-race-*.txt`, the two thin timing margins (`../test-timing-margins.txt`) from `scripts/timing-*.txt`, the restart race of the e2e story (`../test-e2e-restart-race.txt`) and the follow-ups of the review of the test fixes (`../test-review-followups.txt`) from `scripts/e2e-restart-*.txt` and `scripts/followups-*.txt`. `e2e-restart-loopall.sh.txt` runs one test program in many copies at once beside busy loops. `followups-mutations.sh.txt` puts a wrong product or helper in place, runs the named test, and puts the file back with `git checkout --`.
