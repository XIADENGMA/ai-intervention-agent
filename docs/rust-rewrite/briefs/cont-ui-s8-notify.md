# Brief F12b: finish page slice S8 (notifications and the iOS hint)

Slice name: `ui-s8-notify`. Branch: `rust-rewrite-ui-s8-notify`. This continues `f12-s8-notify.md`.

The first worker ran for 300 minutes and the time limit stopped it. Its 14 commits are on the branch (`git log rust-rewrite..HEAD`). The pure rules, the browser wrappers, the notification manager, the iOS hint and their tests against the old scripts are done. The mutation checks of the rules are logged. What was in progress is the test in a real browser. The file `tools/browser/s8_notify.mjs` is untracked and may be incomplete.

## What to do

1. Read `f12-s8-notify.md`, the slice guide, the log of the branch, `docs/rust-rewrite/api/ui-s8-notify.md` and the decision log.
2. Finish `tools/browser/s8_notify.mjs` and run it in Chromium and WebKit (see `tools/ui-dev/README.md`). It must prove the exit criteria of `f12-s8-notify.md` and the rows of the parity section F: the permission state, the notification and its click, the title flash, the sound and the unlock of audio after the first click, a chosen sound file, vibration, the iOS hint and its dismissal, and the registration of the service worker. Compare the Rust page with the old page where the brief says so. A row that a headless browser cannot check goes into your report with the reason.
3. Fix what the browser test finds. Add a unit or vector test for every fix.
4. Update the API map and the decision log.
5. Commit in small verified steps. Before the last commit run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace --no-fail-fast`, `cargo xtask build-ui` and `cargo xtask size-gate`.
6. Stop within 120 minutes. Write the report even if a row is open.
