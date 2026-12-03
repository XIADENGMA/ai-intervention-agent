# Brief F13c: finish page slice settings dialog (S9)

Slice name: `ui-s9-settings`. Branch: `rust-rewrite-ui-s9-settings`. This continues `f13-s9-settings.md`.

The first worker was stopped by the time limit of 280 minutes. Its commits are on the branch (`git log rust-rewrite..HEAD`). The branch holds the manager of the settings dialog with the reply settings, the waits and the flush of the reset, the console level, the message fillers and the config path. The last commit (`wip`) holds `docs/rust-rewrite/api/ui-s9-settings.md`, `docs/rust-rewrite/frontend/evidence/ui-s9-settings.md` and the browser script `tools/browser/s9_settings.mjs`. Read what the files hold before you decide to keep, fix or drop them.

The base `rust-rewrite` moved since your branch was cut. It holds many merged slices, among them the task write routes and the first page slices.

## What to do

1. In your worktree run `git merge rust-rewrite`. Resolve each conflict so that both sides keep their behavior. A conflict in a module list or in a registry usually keeps both lines. Run `cargo xtask build-ui` and the tests of your crates before you go on. Commit the merge.
2. Read `f13-s9-settings.md`, the slice guide `docs/rust-rewrite/frontend/slices.md`, the log of your branch, the API map and the decision log of your slice, and the parity checklist rows of your slice.
3. Check each exit criterion of `f13-s9-settings.md` and each parity row of your slice in a real browser, in Chromium and in WebKit (see `tools/ui-dev/README.md`). Compare with the old page where the brief says so. Fix what fails and add a test for every fix. A row that you cannot check goes into your report with the reason.
4. Finish the API map and the decision log. Every function of the old script has a row in the map.
5. Commit in small verified steps, at least once an hour. A result that is not committed is lost when the run ends. Run each long command with `timeout` (for example `timeout 900`), and never start a command that waits for input.
6. Before the last commit run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace --no-fail-fast`, `cargo xtask build-ui` and `cargo xtask size-gate`. Run `git merge rust-rewrite` once more. If anything came in, run the checks again.
7. Stop within 120 minutes. Do not start a command that runs longer than 10 minutes in the last 15 minutes. Commit, and then write the report, even if a row is open.
