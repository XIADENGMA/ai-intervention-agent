# R1124–R1127 acceptance tip snapshot

Gates tip: `4f8a3eae` on `rust-rewrite` (main fast-forwarded; **not pushed**). Product fix `072286d5`. Live re-run 2026-12-12.

## Product surface

| Slice | Tip evidence |
| --- | --- |
| R1124 six Lottie pool + pick/remember | `aiia-ui-lottie` `ANIMATION_URLS` + `pick_index`; VS Code `NO_CONTENT_LOTTIE_FILES` + `pickNoContentLottieIndex`; web↔vscode bytes match |
| R1125 optimize + freshness | `scripts/optimize_lottie.py`, pre-commit, `make ci` / `test.yml` `--check`; pytest optimizer + assets contracts |
| R1126 permission bar | template/CSS/locales; `permission.rs` render; light-theme action text white; **sync announces change once** |
| R1127 strip Markdown | host `strip_markdown_host` + wasm JS oracle; 154 goldens; `wording_plain` ellipsis; **VS Code** `strip-markdown.js` + `webview.ts` / `webview-notify-core.js` before summarize |

## Gates at tip (live this continuation)

- `make ci` on `072286d5`: exit 0
- pytest: **6683 passed**, 2 skipped, 1344 subtests
- `cargo xtask contract verify`: 285/285
- `cargo xtask contract mcp-verify`: 118/118
- `cargo xtask size-gate`: brotli 424020 ≤ 430000
- `cargo xtask lottie-scan`: 7 files, 0 failed
- `cargo test --workspace --doc`: exit 0, no warning lines (F9 closed)
- `make vscode-check` on `4f8a3eae`: 202 passing, 2 opt-in pending; VSIX includes `extension/strip-markdown.js`
- `AIIA_REAL_TERMINAL_NOTIFIER=1 npm run vscode:test`: 204 passing, 0 pending
- `make pre-commit`; vscode lint; actionlint 9/9
- `cargo audit --no-yanked`: 0
- `sync_vscode_strip_markdown.py --check`: OK
- fail-closed host test: panel omits prompt if strip helper missing
- diff-comb `--commit 072286d5`: No findings

## Intentional remaining differences vs parked Python harness

- No Python `WebFeedbackUI` static-serve class in assets tests (Rust static_routes covers serving).
- No Node VM harness for R1124 draw / R1126 `change_seen` behavioural suites; Rust unit/vector coverage replaces them.
- `ui_notify` goldens include R1126 `window_event` lines from sync (rewritten from Rust).
- VS Code panel loads shared `strip-markdown.js` (`AIIA_stripMarkdown`) before notify-core; CI `sync_vscode_strip_markdown.py --check` locks that file to the Web UI oracle. If the helper is missing, the panel omits the prompt (fail closed).

## Hard stops

- No push / tag / release without new authorization.
- MCP 签收 required before closing `/goal`.
