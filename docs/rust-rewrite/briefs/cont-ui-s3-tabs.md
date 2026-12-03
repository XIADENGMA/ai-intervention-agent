# Brief F7b: finish page slice S3 (tabs and composer parking)

Slice name: `ui-s3-tabs`. Branch: `rust-rewrite-ui-s3-tabs`. This continues `f7-s3-tabs.md`.

The first worker ran for 300 minutes and the time limit stopped it. Its 13 commits are on the branch (`git log rust-rewrite..HEAD`). The pure rules, the tabs, the parking of the composer, the seams, the mutation checks and a browser test (`tools/browser/ui_s3_tabs.mjs`) exist. Two things were not committed: the API map `docs/rust-rewrite/api/ui-s3-tabs.md` (new, may be incomplete) and the folder `docs/rust-rewrite/frontend/evidence/` (read what it holds before you decide to keep it).

## What to do

1. Read `f7-s3-tabs.md`, the slice guide, the log of the branch, the two untracked items, and the decision log.
2. Check each exit criterion of `f7-s3-tabs.md` and the rows of the parity section B, and the draft rows of section D, in a real browser, Chromium and WebKit (see `tools/ui-dev/README.md`), with two or more tasks: tabs, the switch, copy of the id and the link, the unsent bar, the composer of each task, the drafts, the new-task hint, deep links. Compare with the old page where the brief says so. Fix what fails and add a test for every fix. A row that you cannot check goes into your report with the reason.
3. Finish the API map and the decision log. Commit the evidence folder only if the slice guide asks for it.
4. Commit in small verified steps. Before the last commit run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace --no-fail-fast`, `cargo xtask build-ui` and `cargo xtask size-gate`.
5. Stop within 120 minutes. Write the report even if a row is open.
