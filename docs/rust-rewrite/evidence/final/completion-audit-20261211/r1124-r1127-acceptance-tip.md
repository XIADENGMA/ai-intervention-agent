# Acceptance tip snapshot — 2026-12-13

Gates: live re-run 2026-12-15; `make ci`, remaining gates, and the browser suite on `97fd4bb0`. Local only; **not pushed**.

## Product surface

| Slice | Tip evidence |
| --- | --- |
| R1124 six Lottie pool + pick/remember | lottie-scan 7/0; s10 pins the comparison loops to sprout and still fails whichever loop was requested |
| R1125 optimize + freshness | `scripts/optimize_lottie.py --check` inside the clean-tip `make ci` |
| R1126 permission bar | prompt stores and announces; bar reads browser permission; dismiss stays closed on WebKit |
| R1127 strip Markdown | `boot.js` defines `AIIA_stripMarkdown` before `await import`; wasm calls that global; VS Code `strip-markdown.js` still synced |
| Product proxy install files | `serveProduct` answers this checkout's manifest, icons, sounds and worker script, with the product server headers |

## Gates at tip (live this continuation)

- browser suite chromium+webkit on the fork rebuild of `745fa13f`: exit 0, 34 full scores, summary `fork-20261214/run-all.txt`. The score lines match `browser-20261214/run-all.txt`.
- install-file probe: proxy matched the oracle and the Rust server; the checkout files still answered after the oracle stopped
- browser-script lock: 41 passed
- diff-comb commit `946794e3`: coverage 2/2, no findings, receipt `20261213T042742Z-b748da79`
- clean worktree `make ci` on `745fa13f` with the cargo fork: exit 0; pytest **6679 passed**, 18 skipped, 1344 subtests. Log: `fork-20261214/make-ci.txt`. No diagnostic line starts with `warning:` or `error:`. Five lines contain `error:` inside passing test names. The run did not set `CARGO_TARGET_DIR`, and it set `DYLD_LIBRARY_PATH` so `rust-objcopy` can load `libLLVM.dylib`.
- diff-comb `--commit 208b45b6`: coverage 8/9, no findings, exit 0, receipt `20261214T073855Z-c57a9a14`. The skipped file is `fork-20261214/make-ci.txt`. A hand check of that log matched the counts above.
- later rerun on the same worktree: `make ci` exit 0, pytest **6695 passed**, 2 skipped. Logs: `fork-20261214-recheck/`. The two skips are the double-backtick script case and the missing `TODO.md` summary. e2e 13, MCP slow 122, vscode-check 202, real-notifier 204, dependency-audit exit 0, browser suite exit 0 with 34 full scores.
- diff-comb `--commit 6a764409`: coverage 5/5, no findings, exit 0, receipt `20261214T082551Z-6fb7fe5d`.
- diff-comb `--commit 04e8ffce`: coverage 8/9, no findings, exit 0, receipt `20261214T113629Z-e023b18c`. The skipped file is `fork-20261214-recheck/make-ci.txt`. A hand check of that log matched the rerun counts above.
- diff-comb `--commit 246d08eb`: coverage 4/4, no findings, exit 0, receipt `20261214T115801Z-b2def9a0`.
- later `make dependency-audit`: exit 0, 1643 advisories, yanked checker 445 packages and 0 yanked. Logs: `fork-20261214-audit-refresh/`. A bare `cargo audit` still prints 28 yanked timeout lines and exits 0.
- diff-comb `--commit f77728d2`: coverage 7/7, no findings, exit 0, receipt `20261214T122513Z-89658b26`.
- another clean-tree `make ci`: exit 0, pytest **6695 passed**, 2 skipped. Log: `fork-20261214-ci-again/make-ci.txt`.
- `rust-rewrite` dirty `uv.lock` still fails 4 public-lock tests. The file stays uncommitted.
- `cargo xtask contract verify` inside that `make ci`: 285/285
- `cargo xtask contract mcp-verify` inside that `make ci`: 118/118
- `cargo xtask contract mcp-verify --slow` on the fork rerun: 122/122
- `cargo xtask e2e` on the fork rerun: 13 pass, 0 fail, 0 skip
- `cargo xtask size-gate` inside that `make ci`: brotli 423400 ≤ 430000. Page version `aa315d1686de`.
- `cargo xtask lottie-scan` inside that `make ci`: 7 files, 0 failed
- `make vscode-check` on the fork rerun: 202 passing, 2 opt-in pending; VSIX includes `extension/strip-markdown.js`
- `AIIA_REAL_TERMINAL_NOTIFIER=1 npm run vscode:test` on the fork rerun: 204 passing, 0 pending
- `make pre-commit`, vscode lint, and actionlint on the fork rerun: exit 0. Log: `fork-20261214/gates.txt`
- `make dependency-audit` after the browser suite: exit 0, no `warning:` or `error:` line, yanked checker 445 packages and 0 yanked. Earlier runs after the fork install failed on SSL reads from the USTC mirror. A bare Mac `cargo audit` still prints yanked-check timeouts. A live yanked `serde` 1.0.229 failed.

## Intentional remaining differences vs the frozen oracle page

- The current page has a permission notice. Shared controls are compared after that notice is dropped from the compare, and the open dialog must still mark the notice inert.
- WebKit may log `Notification prompting can only be done from a user gesture.` The old page makes the same request. Skipping the request breaks the notify goldens.
- The working-tree `uv.lock` mirror rewrite is unrelated and stays uncommitted.
- A missing install file still goes to the oracle, so the 404 page stays the one the old page gets. The 404 body hash changes from request to request on the oracle itself.

## Hard stops

- No push / tag / release without new authorization.
- diff-comb `--commit 39fe0a36`: coverage 6/7, no findings, receipt `20261214T130110Z-526dac7e`.
- A later browser suite exited 1 on one chromium H-05 fade check, old 73 ms, Rust 148 ms. An isolated chromium s8 retry passed 372/372. The full suite rerun exited 0 with 34 full scores. The fade check bound was not changed.
- diff-comb `--commit 14e592e8`: coverage 8/8, no findings, exit 0, receipt `20261214T183507Z-70247640`.
- diff-comb `--commit b04a3a85`: coverage 4/4, no findings, exit 0, receipt `20261214T184725Z-e022d171`.
- diff-comb `--commit 0abd2b42`: coverage 5/5, no findings, exit 0, receipt `20261214T190604Z-62274fd6`.
- Later `make dependency-audit`: exit 0, 1645 advisories, yanked checker 445 packages and 0 yanked. Bare `cargo audit` still prints 28 yanked timeout lines. cargo-audit remains 0.23.0.
- diff-comb `--commit a0565554`: coverage 7/7, no findings, exit 0, receipt `20261214T200811Z-fb46825c`.
- diff-comb `--commit 622211b9`: coverage 4/4, no findings, exit 0, receipt `20261214T201402Z-e63ef59b`.
- Remaining gates after the browser rerun: all exit 0. e2e 13, MCP slow 122, vscode-check 202, real-notifier 204. The binary hash did not change. Log: `fork-20261214-gates-again/gates.txt`.
- A later `make ci` on `745fa13f` exited 2 because a server port equal to `58579` rewrote `8.58579` to `8.<port>`. The contract now keeps those digits when a digit sits on the far side of the dot. `97fd4bb0`.
- `make ci` on `97fd4bb0`: exit 0, pytest 6695 passed and 2 skipped, contract 285, mcp 118, brotli 423400. Log: `port-20261215/make-ci.txt`.
- Remaining gates on `97fd4bb0`: all exit 0. e2e 13, MCP slow 122, vscode-check 202, real-notifier 204. Binary hash unchanged. Log: `port-20261215/gates.txt`.
- Browser suite on that binary: exit 0, 34 full scores. Score lines equal `fork-20261214-browser-again/run-all.txt`. H-05 bound unchanged. Log: `port-20261215/run-all.txt`.
- diff-comb `--commit f9aab4c0`: coverage 6/6, no findings, receipt `20261214T204120Z-b2598d88`.
- diff-comb `--commit e5833aac`: coverage 2/2, receipt `20261214T231638Z-e687423b`. The sentence-period finding was fixed in `97fd4bb0`.
- diff-comb `--commit 97fd4bb0`: coverage 1/1, receipt `20261214T234513Z-e3046557`. Finding `e27a7137619a` was dismissed.
- diff-comb `--commit e90af018`: coverage 27/28, no findings, exit 0, receipt `20261215T041227Z-bfc693b3`. The skipped file is `port-20261215/make-ci.txt`. A hand check matched 413 ok, pytest 6695 passed and 2 skipped, and brotli 423400.
- diff-comb `--commit 8ea6537f`: coverage 7/7, no findings, exit 0, receipt `20261215T050742Z-34cebfca`.
- diff-comb `--commit e4e2c359`: coverage 7/7, no findings, exit 0, receipt `20261215T051817Z-efc6b958`.
- diff-comb `--commit 44a82c43`: coverage 6/6, no findings, exit 0, receipt `20261215T052844Z-86cfde2b`.
- The old accept worktree directory was missing. A new detached worktree was added at `/Users/xiadengma/Downloads/arch/aiia-accept-97fd4bb0` on `97fd4bb0`.
- Restored-tree `make ci`: exit 0, pytest 6679 passed and 18 skipped, contract 285, mcp 118, brotli 423400. Binary hash after rebuild `bcab38f7...`. Wasm hash unchanged. Log: `/tmp/aiia-f2/make-ci-97fd4bb0-recheck.log`.
- crates.io still lists cargo-audit 0.23.0 as the newest version. F2 stays open.
- diff-comb `--commit eb00d79b`: coverage 6/6, no findings, exit 0, receipt `20261215T054505Z-df243998`.
- **157b3002** retries yanked sparse-index **IncompleteRead** so `make dependency-audit` can finish on flaky mirrors. Measured PASS: official index and USTC default home, **1650** advisories, yanked **445/0**, logs under `port-20261215/dependency-audit-after-157b-*.txt`.
- Browser recheck on **`bcab38f7...`** started **2026-12-15T06:42:24Z**; Chromium **17/17** green; WebKit through **s12_pages** green; **webkit s13_a11y–g_page_c** tail **resumed** after abort — `port-20261215/browser-recheck.txt`. Wrapper `/tmp/aiia-f2/browser-97fd4bb0-recheck.log`.
- diff-comb **`157b3002`**: coverage 3/3, no findings, exit 0, receipt **`20261215T090957Z-26391ebe`**.
- MCP 签收 required before closing `/goal`.
