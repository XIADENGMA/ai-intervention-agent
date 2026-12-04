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
| `scripts/` | | The scripts that produced the logs, and the helpers that wrote the audit. They have the suffix `.txt` so that nothing runs by accident. In each copy the first line `#!...` is turned into a comment that starts with `# original first line:`, because the repository's hook `check-shebang-scripts-are-executable` refuses a shebang in a file that is not executable. To run one, copy it, drop the suffix, put the original first line back, and read it first: the paths in it are the paths of the machine that ran it. |

The audit was filled from these logs by `scripts/audit-fill.py.txt` and `audit-manual.py.txt`, and its counts were refreshed by `audit-apply-counts.py.txt`. After the review of area E it was edited by hand in a few places (the decision rows `decisions.tsv:144` and `:145` say where).

Between the first and the second Linux run, product code did not change. Only four test and test-bench files changed (`crates/ai-intervention-agent/tests/gap_mcp_support/mod.rs`, `crates/ai-intervention-agent/tests/gap_mcp_wait.rs`, `crates/aiia-contract/src/mcp/run.rs`, `crates/aiia-contract/src/mcp/scenario.rs`). The audit has the command that proves it.

## Cuts

- In the `06-test` logs, the lines `test <name> ... ok` are removed. There is one such line for each passing test (4,387 in the second Linux run), and they made the files 4 times as large. The lines `test result:` stay, and the counts in the audit are the sums of those lines. A failing test keeps its lines.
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

On Linux, `scripts/linux-run.sh.txt` archives one commit and runs the stages of `scripts/linux-stages.sh.txt` in a container. `scripts/final-verify.sh.txt`, `final-rerun.sh.txt` and `final-rerun3.sh.txt` are the three Mac rounds. `scripts/linux-loop.sh.txt` and `linux-verify-loop.sh.txt` repeat one test or one verification many times, which is how the two flaky tests of the Linux runs were reproduced and then shown fixed (`../linux-flake-cadence.txt`, `../mcp-wait-gap.txt`).
