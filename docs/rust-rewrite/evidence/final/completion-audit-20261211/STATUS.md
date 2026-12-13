# Status — 2026-12-13 permission, CSP strip, proxy install files, and browser acceptance

**Gates tip:** product `946794e3` on `rust-rewrite`. **Not pushed.** This evidence commit sits on top. Local `main` is fast-forwarded after both commits.

This file records the live gates after the WebKit dismiss fix, the CSP strip helper, the browser-harness alignment, and the product proxy serving this checkout's install files.

## Product

- The permission prompt stores and announces the browser answer, including a WebKit `denied` while `Notification.permission` stays `default`.
- The bar is drawn from the browser permission, so that unconfirmed answer does not reopen a dismissed notice.
- The gesture handler syncs the browser permission and does not announce the correction.
- Notification Markdown is stripped by `boot.js` before the wasm glue starts. The page no longer calls `new Function`. A missing helper leaves the body empty.
- The browser proxy serves the current Rust shell, the current `/static/` files, and this checkout's manifest, icons, sounds and worker script. The old page stays on the frozen oracle.
- While those install files still match the oracle, the proxy answers them with the same status, type, cache and size as the old page and the Rust server. After the oracle stops, the proxy still returns the checkout manifest and worker script.

## Gates (live this continuation)

All exit 0 unless noted:

- chromium+webkit `tools/browser/run-all.sh` after the proxy change: work `/private/tmp/aiia-browser-runs-20261213d`, log `/tmp/aiia-browser-run-all9.log`, exit 0. 34 script-engine rows, each score full. Every K-02 line reports 0 unallowed errors, warnings, and page errors.
- install-file probe: proxy, oracle and Rust server matched on the manifest, icons, sounds and worker script. After the oracle stopped, the proxy still returned the checkout `/manifest.webmanifest` and `/notification-service-worker.js`. A 404 body hash varies on the oracle itself, so that hash is not a parity signal.
- `tests/test_browser_scripts_firefox.py`: 41 passed
- diff-comb `--commit 946794e3`: coverage 2/2, no findings, exit 0, receipt `20261213T042742Z-b748da79`
- `make ci` on a clean worktree of `84314002`: exit 0. fmt, clippy, wasm clippy, rustdoc, Windows clippy, build-ui, size-gate, lottie-scan, workspace tests, contract 285, mcp 118, the tool checks, and pytest all passed. pytest: **6684 passed**, 3 skipped, 1344 subtests. The log has no `warning:` or `error:` line. Workspace tests: 413 `test result: ok` lines, 0 FAILED. The worktree stayed clean.
- The product checkout still has an uncommitted `uv.lock` rewrite that names `mirrors.aliyun.com`. That file is not part of this change. The clean worktree uses the committed public lock.
- size-gate after the boot reorder: brotli **423854 ≤ 430000**, version `06441662019c`
- lottie-scan: **7 files, 0 failed**
- workspace tests inside the clean `make ci`: 413 `test result: ok` lines, 0 FAILED; the log printed no `warning:` or `error:`
- On the clean worktree of `1ae889ae`: `cargo xtask e2e` **13 pass, 0 fail, 0 skip**; `cargo xtask contract mcp-verify --slow` **122/122**; `make vscode-check` **202 passing**, 2 pending; VSIX 2.94 MB and `extension/strip-markdown.js` 3193 bytes; real-notifier run **204 passing**; `npm run vscode:lint` exit 0; actionlint 1.7.12 on 9 workflows exit 0 with empty output; `cargo audit --no-yanked` exit 0; `make dependency-audit` exit 0; `make pre-commit` Passed, including the public-lock hook.
- Full `cargo audit` still exits 0 and still prints yanked-check timeout `error:` lines (F2). The check allows 10 seconds per crate. A parallel read of the official sparse index took up to 12.91 seconds for the slowest crate. This Mac's cargo config sends the index through the USTC mirror, and a parallel read of that mirror failed for 322 of 445 crates. `cargo audit --no-fetch` exits 0 and prints no `error:` line, because it reads the local index cache.
- An independent read of `https://index.crates.io` for every crates.io package in `Cargo.lock` found 445 packages, 0 fetch failures, and 0 yanked locked versions.

## Open

- Human MCP 签收 to close the `/goal /check` goal
- Push / tag / release: hard stop until newly authorized
- F8: publish / version bump / first GitHub release dry-run (owner decision)
- F2: full `cargo audit` still prints yanked-check timeout lines on this Mac. The locked crates.io versions were checked another way: 445 packages, 0 yanked. Vulnerability proof remains `cargo audit --no-yanked`.
- Working-tree `uv.lock` mirror rewrite stays uncommitted
