# Status — 2026-12-13 permission, CSP strip, proxy install files, and browser acceptance

**Gates tip:** after `~/.cargo/bin/cargo` became huacnlee/cargo 0.103.0-2, `make ci`, the remaining gates, the dependency gate, and the browser suite were rerun on the clean worktree of `745fa13f`. **Not pushed.** The earlier green runs used rustup cargo 1.100.1.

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

- chromium+webkit `tools/browser/run-all.sh` on the clean tree of `21b072d1`: work `/private/tmp/aiia-browser-runs-20261214b`, summary `browser-20261214/run-all.txt`, exit 0. 34 script-engine rows, each score full. Every K-02 line that opened a Rust page reports 0 unallowed errors, warnings, and page errors. The earlier green run used the same scores.
- install-file probe: proxy, oracle and Rust server matched on the manifest, icons, sounds and worker script. After the oracle stopped, the proxy still returned the checkout `/manifest.webmanifest` and `/notification-service-worker.js`. A 404 body hash varies on the oracle itself, so that hash is not a parity signal.
- `tests/test_browser_scripts_firefox.py`: 41 passed
- diff-comb `--commit 946794e3`: coverage 2/2, no findings, exit 0, receipt `20261213T042742Z-b748da79`
- `make ci` on a clean worktree of `84314002`: exit 0. fmt, clippy, wasm clippy, rustdoc, Windows clippy, build-ui, size-gate, lottie-scan, workspace tests, contract 285, mcp 118, the tool checks, and pytest all passed. pytest: **6684 passed**, 3 skipped, 1344 subtests. The log has no `warning:` or `error:` line. Workspace tests: 413 `test result: ok` lines, 0 FAILED. The worktree stayed clean.
- The product checkout still has an uncommitted `uv.lock` rewrite that names `mirrors.aliyun.com`. That file is not part of this change. The clean worktree uses the committed public lock.
- size-gate after the boot reorder: brotli **423854 ≤ 430000**, version `06441662019c`
- lottie-scan: **7 files, 0 failed**
- workspace tests inside the clean `make ci`: 413 `test result: ok` lines, 0 FAILED; the log printed no `warning:` or `error:`
- On the clean worktree of `18955469`: `cargo xtask e2e` **13 pass, 0 fail, 0 skip**; `cargo xtask contract mcp-verify --slow` **122/122**; `make vscode-check` **202 passing**, 2 pending; VSIX 2.94 MB, `BUILD_ID` `18955469`, and `extension/strip-markdown.js` 3193 bytes; real-notifier run **204 passing**, 0 pending; `npm run vscode:lint` exit 0; actionlint 1.7.12 exit 0 with empty output; `make dependency-audit` exit 0, yanked checker **445 packages, 0 yanked**; `make pre-commit` Passed. The log `rest-18955469/gates.txt` has no `warning:` or `error:` line. The two pending host tests are the bundled-binary escape checks, and the real-notifier run executed them.
- Full `cargo audit` on this Mac still exits 0 and still prints yanked-check timeout lines. Today's rerun on the current lock: 33 such lines, 1641 advisories, 455 crate dependencies. The same tool, pointed at the official index from a directory outside the home config walk, printed 276 timeout lines and still exited 0. A local proxy that limited the USTC mirror to 8 requests in flight still left 77 timeout lines; the proxy itself recorded 395 hits and 0 upstream failures.
- `cargo audit --no-fetch` on this checkout exits 0 and prints no error line. It reads the local cache and does not refresh it. An empty cache with the same flag prints `couldn't check if the package is yanked` and still exits 0. After a live fetch, the cached check still reports yanked `serde` 1.0.229 and `--deny yanked` exits 1. Logs: `f2-20261213/`.
- Linux container `cargo-audit audit` on the current lock, with `RUSTUP_TOOLCHAIN=1.100.1`, exits 0, loads 1641 advisories, scans 455 crate dependencies, and prints no error, warning, or yanked line. A run without that toolchain setting printed `warning: couldn't update crates.io index` because rustup could not download a toolchain manifest. That warning run still exited 0, and it is not the yanked proof. Logs: `f2-20261214/`. `Cargo.lock` still pins `serde` 1.0.230. The lock has 445 crates.io packages and 433 unique names.

## Open

- Human MCP 签收 to close the `/goal /check` goal
- Push / tag / release: hard stop until newly authorized
- F8: publish / version bump / first GitHub release dry-run (owner decision)
- F2: a bare `cargo audit` on this Mac still prints yanked-check timeout lines. `make dependency-audit` no longer runs that burst. It runs `cargo audit --no-yanked`, then `scripts/yanked_crates.py`. The clean worktree of `e80db8ce` ran that gate: exit 0, and the log has no `warning:` or `error:` line. The yanked checker passed 445 crates.io packages on this Mac and in the Linux container. A live lock of yanked `serde` 1.0.229 failed with exit 1. The release workflow still runs the full `cargo-audit audit`.
- After the cargo fork install, the clean worktree of `745fa13f` reran the gates. Logs: `fork-20261214/`. The passing `make ci` did not set `CARGO_TARGET_DIR`, because the fork warns when that variable is set. It set `DYLD_LIBRARY_PATH` to the 1.100.1 toolchain `lib` directory, because `rust-objcopy` otherwise fails to load `libLLVM.dylib` and the build prints a warning. With those two conditions, `make ci` exited 0. pytest **6679 passed**, 18 skipped, 1344 subtests. Workspace tests: 413 `test result: ok` lines, 0 FAILED. contract **285**, mcp **118**. size-gate brotli **423400**, page version `aa315d1686de`. lottie-scan **7 files, 0 failed**. The log has no diagnostic line that starts with `warning:` or `error:`. Five lines contain the substring `error:` inside passing test names in `mcp::pyerror` and `service::error`. The worktree stayed clean.
- On that same worktree: e2e **13/13**; MCP slow **122/122**; vscode-check **202 passing**, 2 pending; real-notifier **204 passing**; pre-commit Passed; vscode lint exit 0; actionlint exit 0 with empty output; VSIX `BUILD_ID` `745fa13f`; `extension/strip-markdown.js` 3193 bytes. `gates.txt` has no `warning:` or `error:` line.
- `make dependency-audit` failed several times after the fork install. The yanked checker could not read some USTC index records: SSL unexpected EOF. After the browser suite it exited 0. yanked checker **445 packages, 0 yanked**. The passing log has no `warning:` or `error:` line.
- Browser suite on the rebuilt page: exit 0, 34 full scores, no skip. The score lines match `browser-20261214/run-all.txt`. Summary: `fork-20261214/run-all.txt`.
- diff-comb `--commit 208b45b6`: coverage 8/9, no findings, exit 0, receipt `20261214T073855Z-c57a9a14`. `fork-20261214/make-ci.txt` was skipped as too large. A hand check of that log matched 413 `test result: ok` lines, pytest 6679, and brotli 423400.
- The same clean worktree of `745fa13f` was rerun later the same day. Logs: `fork-20261214-recheck/`. `make ci` exited 0. pytest **6695 passed**, 2 skipped, 1344 subtests. A separate `pytest -rs` run named the two skips: the double-backtick script case, and the missing `TODO.md` summary. The stored 12:32 run had printed 6679 passed and 18 skipped. Root `node_modules` on that worktree was dated 13:04, after the stored run. Workspace tests: 413 `test result: ok` lines, 0 FAILED. contract **285**, mcp **118**. size-gate brotli **423400**, page version `aa315d1686de`. lottie-scan **7 files, 0 failed**. The log has no diagnostic line that starts with `warning:` or `error:`.
- On that rerun: e2e **13/13**; MCP slow **122/122**; vscode-check **202 passing**, 2 pending; real-notifier **204 passing**; pre-commit Passed; vscode lint exit 0; actionlint exit 0 with empty output; `make dependency-audit` exit 0, yanked checker **445 packages, 0 yanked**. `gates.txt` has no `warning:` or `error:` line. A first pre-commit attempt failed because `cargo` was not on PATH. The recorded rerun put `~/.cargo/bin` on PATH.
- Browser suite on that rerun: exit 0, 34 full scores, no skip. The score lines match `fork-20261214/run-all.txt`. Summary: `fork-20261214-recheck/run-all.txt`.
- diff-comb `--commit 6a764409`: coverage 5/5, no findings, exit 0, receipt `20261214T082551Z-6fb7fe5d`.
- diff-comb `--commit 04e8ffce`: coverage 8/9, no findings, exit 0, receipt `20261214T113629Z-e023b18c`. `fork-20261214-recheck/make-ci.txt` was skipped as too large. A hand check of that log matched 413 `test result: ok` lines, pytest 6695 passed and 2 skipped, and brotli 423400.
- diff-comb `--commit 246d08eb`: coverage 4/4, no findings, exit 0, receipt `20261214T115801Z-b2def9a0`.
- A later `make dependency-audit` on the clean worktree of `745fa13f` exited 0. The advisory database now loads **1643** advisories. yanked checker **445 packages, 0 yanked**. The log has no `warning:` or `error:` line. Logs: `fork-20261214-audit-refresh/`. The new advisories name `oxml`, `slack-morphism`, and `uu_split`. This `Cargo.lock` does not contain those crate names.
- A bare `cargo audit` on that worktree still exits 0 and still prints **28** yanked-check timeout lines. cargo-audit remains 0.23.0. F2 stays open.
- diff-comb `--commit f77728d2`: coverage 7/7, no findings, exit 0, receipt `20261214T122513Z-89658b26`.
- Another `make ci` on the clean worktree of `745fa13f` exited 0. pytest **6695 passed**, 2 skipped, 1344 subtests. Workspace tests: 413 `test result: ok` lines, 0 FAILED. contract **285**, mcp **118**. brotli **423400**, page version `aa315d1686de`. The log has no diagnostic line that starts with `warning:` or `error:`. Log: `fork-20261214-ci-again/make-ci.txt`.
- The `rust-rewrite` checkout still has the uncommitted mirror `uv.lock`. The public-lock tests on that checkout exited 1: 4 failed, 24 passed. Log: `fork-20261214-ci-again/dirty-lock-tests.txt`. The clean worktree is the acceptance tree.
- diff-comb `--commit 39fe0a36`: coverage 6/7, no findings, receipt `20261214T130110Z-526dac7e`. `fork-20261214-ci-again/make-ci.txt` was skipped as too large. A hand check of that log matched 413 `test result: ok` lines, pytest 6695 passed and 2 skipped, and brotli 423400.
- A later browser suite on the same rebuilt binary exited 1. Only chromium `s8_notify` was 371/372. H-05 fade, stored entry not dismissed: old 73 ms, Rust 148 ms. WebKit s8 passed 372/372. Log: `fork-20261214-browser-again/failed-run.txt`.
- An isolated chromium `s8_notify` retry exited 0, 372/372. The same stored-entry fade was old 14 ms, Rust 93 ms.
- The full suite was rerun on the same binary. Exit 0, 34 full scores, no skip. The score lines match `fork-20261214-recheck/run-all.txt`. Chromium stored-entry fade was old 39 ms, Rust 46 ms. WebKit stored-entry fade was old 6 ms, Rust 13 ms. Logs: `fork-20261214-browser-again/`. The check bound was not changed. The worktree stayed clean.
- diff-comb `--commit 14e592e8`: coverage 8/8, no findings, exit 0, receipt `20261214T183507Z-70247640`. A first call with `--model auto` exited 2, because this tool roster does not include `auto`. The recorded review used the roster model. The exit codes are in `fork-20261214-browser-again/review-exit.txt`.
- diff-comb `--commit b04a3a85`: coverage 4/4, no findings, exit 0, receipt `20261214T184725Z-e022d171`.
- diff-comb `--commit 0abd2b42`: coverage 5/5, no findings, exit 0, receipt `20261214T190604Z-62274fd6`.
- After the browser rerun, `make dependency-audit` on the clean worktree of `745fa13f` exited 0. The advisory database loads **1645** advisories. yanked checker **445 packages, 0 yanked**. The log has no `warning:` or `error:` line. Logs: `fork-20261214-audit-again/`. The new advisories name `ecdsa` and `s2n-quic`. This `Cargo.lock` does not contain those crate names.
- A bare `cargo audit` on that worktree still exits 0 and still prints **28** yanked-check timeout lines. crates.io still lists cargo-audit **0.23.0** as the newest version. F2 stays open.
- diff-comb `--commit a0565554`: coverage 7/7, no findings, exit 0, receipt `20261214T200811Z-fb46825c`.
- The earlier clean run of `04384a9c`, before the fork install, had the same pytest count and brotli **423854**. diff-comb `--commit 04384a9c`: coverage 7/7, no findings, exit 0, receipt `20261213T235805Z-1d0a121a`.
- Working-tree `uv.lock` mirror rewrite stays uncommitted
