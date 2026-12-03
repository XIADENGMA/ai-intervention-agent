# Brief W27c: finish the notifier of the MCP process

Slice name: `mcp-notifier`. Branch: `rust-rewrite-mcp-notifier`. This continues `w27-mcp-notifier.md`. Read that brief first. It is the task.

The first worker was stopped from outside after 140 minutes. Its commits are on the branch (`git log rust-rewrite..HEAD`): `ManagerNotifier` with the push and the retraction, the wiring in `serve_stdio`, the vectors of the title, the cut message and the metadata, and a test on the real manager against a fake Bark server. The last commit (`wip`) holds the first MCP scenario `mcp_notify_push_and_retract` and the change of the MCP scenario driver that hosts the fake Bark server (`crates/aiia-contract/src/mcp/{run,scenario,normalize}.rs`). Read that change before you decide to keep it. Not done: the other scenarios, the API map `docs/rust-rewrite/api/mcp-notifier.md`, the report of the Python tests that you found, and the final checks.

The base `rust-rewrite` moved. It now holds the task write routes, the small routes, the local images slice (it changed `mcp/rpc.rs`, `mcp/server.rs` and `main.rs`) and more.

## What to do

1. In your worktree run `git merge rust-rewrite`. Resolve the conflicts so that both sides keep their behavior. The wiring of `serve_stdio` and of the seams in `mcp/server.rs` and `main.rs` is where you will meet them. Run the MCP tests before you go on. Commit the merge.
2. Re-read `w27-mcp-notifier.md`. Check each item of "Details that need care" and each test under "Tests you must write" against the branch. Do what is missing.
3. Write the MCP scenarios `mcp_notify_<case>`. Record each from the Python server, and verify it against the Rust server (`cargo xtask contract mcp-record <names>` and `cargo xtask contract mcp-verify <names>`). The cases to cover at least: a push with Bark configured and `bark_retract` on, and its retraction when the task is answered; a retraction when the call is cancelled; a retraction at the exit of the server; a prompt with multi-byte characters near the cut at 100 characters; `bark_markdown` on with a long prompt (the full message key and its cut); a Bark server that answers with an error; Bark off.
4. Write the API map and the decision log. List the Python tests that you found and the Rust test that covers each. Name every difference that you could not remove.
5. Run the checks and fix what fails: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace --no-fail-fast`, `cargo xtask contract mcp-verify`, `cargo xtask contract verify`. `tests/mcp_exit_path.rs` must pass without changes.
6. Commit in small verified steps, at least once an hour. Run each long command with `timeout` (for example `timeout 1200`). Never start a command that waits for input.
7. Stop within 120 minutes. Do not start a command that runs longer than 10 minutes in the last 15 minutes. Commit, and then write the report, even if an item is open.
