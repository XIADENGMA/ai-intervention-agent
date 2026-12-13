# Acceptance tip snapshot — 2026-12-13

Gates: live re-run 2026-12-13; product `6fac5d04`. Local only; **not pushed**.

## Product surface

| Slice | Tip evidence |
| --- | --- |
| R1124 six Lottie pool + pick/remember | lottie-scan 7/0; s10 pins the comparison loops to sprout and still fails whichever loop was requested |
| R1125 optimize + freshness | `scripts/optimize_lottie.py --check` inside `make ci` |
| R1126 permission bar | prompt stores and announces; bar reads browser permission; dismiss stays closed on WebKit |
| R1127 strip Markdown | `boot.js` defines `AIIA_stripMarkdown` before `await import`; wasm calls that global; VS Code `strip-markdown.js` still synced |

## Gates at tip (live this continuation)

- browser suite chromium+webkit: exit 0, 34 full scores
- isolated pytest: **6684 passed**, 3 skipped, 1344 subtests
- `cargo xtask contract verify`: 285/285
- `cargo xtask contract mcp-verify`: 118/118
- `cargo xtask contract mcp-verify --slow`: 122/122
- `cargo xtask e2e`: 13/13
- `cargo xtask size-gate`: brotli 423854 ≤ 430000
- `cargo xtask lottie-scan`: 7 files, 0 failed
- `make vscode-check`: 202 passing, 2 opt-in pending; VSIX includes `extension/strip-markdown.js`
- `AIIA_REAL_TERMINAL_NOTIFIER=1 npm run vscode:test`: 204 passing, 0 pending
- isolated `make pre-commit`; vscode lint; actionlint 9/9
- `cargo audit --no-yanked`: 0

## Intentional remaining differences vs the frozen oracle page

- The current page has a permission notice. Shared controls are compared after that notice is dropped from the compare, and the open dialog must still mark the notice inert.
- WebKit may log `Notification prompting can only be done from a user gesture.` The old page makes the same request. Skipping the request breaks the notify goldens.
- The working-tree `uv.lock` mirror rewrite is unrelated and stays uncommitted.

## Hard stops

- No push / tag / release without new authorization.
- MCP 签收 required before closing `/goal`.
