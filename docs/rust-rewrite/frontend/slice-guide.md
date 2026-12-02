# Guide for the page slices S2 to S10

Read these first, in this order: `docs/rust-rewrite/worker-guide.md`, `docs/rust-rewrite/frontend/worker-guide-ui.md`, then this file. Your brief names your slice. `frontend/slices.md` section 2 is the full description of it.

## Where you start

Your branch starts from the merged tree that holds the foundation (S1) and the pure logic of the first wave:

- `aiia-ui`: `Els`, `AppCtx`, the seam traits with test doubles, `boot.rs` (the registry of slices), the wrappers of `aiia-ui-web`, `cargo xtask build-ui`, `size-gate`.
- `aiia-ui-core`: the logic that the first wave ported with vectors (`countdown`, `backoff`, `leader`, `task_diff`, `sse_events`, `drafts`, `bytes`, `slash`, `shortcuts`, `i18n`, `image_rules`, `settings_rules`). Use these modules. Do not write a second copy of a rule. When a rule you need is missing, add it to the module that owns it and say so in your report.
- `aiia-ui-render`, `aiia-ui-lottie`: the Markdown pipeline and the animation player.

Read the API maps `docs/rust-rewrite/api/ui-*.md` to find the Rust name of each piece.

## How to port a slice

1. Read every JavaScript line of your ranges, and the tests under `tests/` that name your files. Make a list of what a user, the server, another script or a test can observe: element ids, class names, `data-*` and ARIA attributes, text, custom events (`theme-changed`, `aiia:langchange`, `aiia:tri-state-panel-ready`, and so on), storage keys and formats, requests (method, URL, headers, body, error handling), timers and their numbers, the order of steps. Keep all of them. Write the list into `docs/rust-rewrite/api/ui-<slice>.md` as a table, with the Rust place or "dropped" and the reason.
2. Put logic that does not touch the browser in `aiia-ui-core` and prove it with JS vectors (see `worker-guide-ui.md`). Put the rest in `aiia-ui` under a module of your own (`crates/aiia-ui/src/<module>.rs`). Do not edit the modules of other slices. Add one `init` function to the registry in `boot.rs` and, when you add a field to `AppCtx`, one line there.
3. Use the seams (`slices.md` section 4). A seam that another slice owns has a test double: use it until the real one merges. A seam that you own has to match its signature in the table. If the signature is wrong, change it in your slice and log why.
4. Port by feature, not by line order. Each feature is done when its rows of `parity-checklist.md` pass.
5. Keep the order of effects. Many bugs of the old page are timing bugs. Where the old code waits for `requestAnimationFrame`, a microtask or a timer, wait for the same thing.
6. Do not delete old JavaScript files. The cutover does that at the end.

## How to test a slice in a browser

Use the dev server in `tools/ui-dev/` (read its `README.md`). The lead is writing it and will merge it into `rust-rewrite` soon. When your branch has no `tools/ui-dev/` yet and you are ready for browser tests, run `git merge rust-rewrite` in your worktree. That is not a branch switch and the guide allows it. Until it arrives, the harness inside `tools/browser/s1_foundation.mjs` (oracle, shell copy, proxy with `hold` and `patches`) is the model. Do not copy it into your own file: wait for `tools/ui-dev/` or build on the merged one. Read `docs/rust-rewrite/frontend/s1-integration.md` for the shell and the CSP. It serves the page shell of the Python oracle with the WASM loader in place of the old scripts, and proxies the API to the oracle. Open the same oracle in a second browser context with the old scripts. For each row of your sections in `parity-checklist.md`, run the same steps on both pages and compare what the row names. Script the rows marked `A` with Playwright (install it in a temporary folder; the browsers are cached in `~/Library/Caches/ms-playwright`). Chromium and WebKit are the targets. Write the result of each row into `docs/rust-rewrite/frontend/evidence/<slice>.md`: row id, engine, pass or fail, and for a fail the difference and the cause. A slice is done when no row of its sections fails, or the failure is a documented, accepted difference with the owner's reason.

## What to hand back

The worker guide's list, with the API map at `api/ui-<slice>.md`, the evidence file, the brotli size that your slice adds to the WASM bundle (`cargo xtask build-ui`, `size-gate`), and a list of what the next slice needs from yours.
