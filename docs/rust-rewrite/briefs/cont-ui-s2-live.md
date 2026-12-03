# Brief F6b: finish page slice S2 (live updates)

Slice name: `ui-s2-live`. Branch: `rust-rewrite-ui-s2-live`. This continues `f6-s2-live.md`.

The first worker ran for 300 minutes and the time limit stopped it. Its commits are on the branch (`git log rust-rewrite..HEAD`). It was in its last phase, the mutation checks and the documents. It left edits that are not committed:

- `crates/aiia-ui/src/tasks_sync/facts.rs` (5 lines)
- `docs/rust-rewrite/decisions/ui-s2-live.tsv` (23 lines, mutation checks)
- `tools/browser/s2_live.mjs` and `tools/golden/js/ui_s2_live.mjs`
- `docs/rust-rewrite/api/ui-s2-live.md` (new, 184 lines, may be incomplete)

## What to do

1. Read `f6-s2-live.md`, the slice guide, and the log of the branch. Read the uncommitted edits with `git diff` and read the untracked document. Keep what is right. Run the tests before you commit it.
2. Check each exit criterion of `f6-s2-live.md` and the rows of the parity sections B and H that S2 owns, in a real browser, Chromium and WebKit (see `tools/ui-dev/README.md`): leader election with two tabs, the offline states and the recovery when the server is killed and comes back, the heartbeat, the gap warning, `Last-Event-ID` replay, the polling fallback when `EventSource` fails, the sign-in gate, the prompts fetch. A row that you cannot check goes into your report with the reason.
3. Finish the API map `docs/rust-rewrite/api/ui-s2-live.md` and the decision log.
4. Commit in small verified steps. Before the last commit run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace --no-fail-fast`, `cargo xtask build-ui` and `cargo xtask size-gate`.
5. Stop within 120 minutes. Write the report even if a row is open.
