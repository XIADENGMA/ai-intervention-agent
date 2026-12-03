# Brief W28-C: the 2026-07-28 protocol era of the MCP server (continuation)

Slice name: `mcp-modern`. Branch: `rust-rewrite-mcp-modern`. This continues `w28-mcp-modern.md`. Read it first, in full. It holds the goal, the Python code to read and the tests to write. Everything in it still holds. Read `docs/rust-rewrite/worker-guide.md` too.

## What the first run did

The first run ended on its 150 minute limit. It spent the time on research and on the recorded contract. Its commits and the merge of the base are in your tree.

- 28 scenarios `contract/mcp/mcp_modern_*.json` with goldens, recorded from the Python server: discover, lists, resources, prompts, log level, calls (plain, quiet, with progress, cancelled, with a warning, with the input closed), subscriptions, notifications, removed methods, meta errors, tool errors, dotted keys, the error statistics, the rate limit, an unsupported version, the first frames of a connection (kept, dropped, envelope, lines, eof) and two mixed-era cases. `mcp_modern_discover` is still in `contract/mcp/pending.txt`.
- `crates/ai-intervention-agent/src/mcp/modern/`: `envelope.rs` (the era of a message), `params.rs` (the checks that pydantic does on the params of each method, 840 lines), `schema.rs`, `shape.rs`. The vectors `contract/vectors/mcp_modern_params.json.gz` and the test `tests/vectors_mcp_modern_params.rs` replay the recorded checks. `mcp/pyerror.rs` got the error types that the new era needs (`Literal`, `FloatType`, `FloatParsing`) and the backticks around a location item that holds a dot.
- It compiled when the run ended. Nothing calls the new module yet: `rpc.rs`, `server.rs` and `protocol.rs` are as they were (only `protocol::instructions` became `pub(crate)`).
- No document, no decision row, no API page.

## What is left (in this order)

1. Read the scenarios and the golden of `mcp_modern_discover` first. Run `cargo xtask contract mcp-verify 'mcp_modern_*'` to see all of them fail, and keep that output as the baseline.
2. Wire the era into `mcp/rpc.rs`: the first-frames rule (what fixes the era of a connection, from the scenarios `mcp_modern_first_frames_*` and `mcp_modern_mixed_*`), then `server/discover`, then each method of the era, then the errors. Put the new code in `mcp/modern/`. Keep the edits of `rpc.rs`, `server.rs` and `protocol.rs` small. The handshake era must stay byte-equal: `cargo xtask contract mcp-verify` for every scenario that is not `mcp_modern_*` must stay green after each step.
3. Make the scenarios pass one at a time, the smallest first. After each one, commit. Remove `mcp_modern_discover` from the pending list when it passes. If a scenario shows that the recording is wrong (for example it depends on the time or on the name of the directory), fix the harness or the recorder and say so in the decision log. Never change a golden to make Rust pass.
4. The call paths (`mcp_modern_call*`): progress, cancel, the closed input, the warning. Use the code of the handshake era for the wait for the Web UI. Do not copy it.
5. The real client: a test that runs the `mcp` Python client in auto mode against the Rust binary when `AIIA_ORACLE_PYTHON` can import `mcp` (the test prints a note and passes when it cannot). The probe with `server/discover` must succeed, and the client must reach the tool in the new era and in the handshake era, with the same text as the Python server.
6. Documents: `docs/rust-rewrite/api/mcp-modern.md` (the form of the other maps: Python name, Rust path, the differences that stay), the sentence on the 2026-07-28 era in `docs/rust-rewrite/api/mcp.md`, and the decision rows (`AIIA_SLICE=mcp-modern tools/decide.sh ...`).

## Rules

- Hooks run `ruff` and `ty` on Python files, so a recorder must pass both. `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace --no-fail-fast` must pass before the last commit.
- Never use `git commit --no-verify`. If a hook rewrites a file and stops the commit, run `git add -A` and commit again.
- Undo each probe edit of product code with `git checkout -- <file>` in the same shell command that reads its result, and read `git diff --stat` before every commit.
- Run each long command with `timeout` (for example `timeout 1500`). The machine is loaded: a timing failure is run again alone before you call it a failure. The contract harness claims server ports in `/private/tmp/aiia-contract-ports/`: do not delete that folder.
- Commit at least once an hour. Stop within 150 minutes. Do not start a command that runs longer than 10 minutes in the last 15 minutes. Commit, then write the report, even if an item is open, and list each open item with the file and the reason.
