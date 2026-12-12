# R1124–R1127 acceptance tip snapshot

Tip: `f21cf220` on `rust-rewrite` (main fast-forwarded; **not pushed**).

## Product surface

| Slice | Tip evidence |
| --- | --- |
| R1124 six Lottie pool + pick/remember | `aiia-ui-lottie` `ANIMATION_URLS` + `pick_index`; VS Code `NO_CONTENT_LOTTIE_FILES` + `pickNoContentLottieIndex`; web↔vscode bytes match |
| R1125 optimize + freshness | `scripts/optimize_lottie.py`, pre-commit, `make ci` / `test.yml` `--check`; pytest optimizer + assets contracts |
| R1126 permission bar | template/CSS/locales; `permission.rs` render; light-theme action text white; **sync announces change once** |
| R1127 strip Markdown | host `strip_markdown_host` + wasm JS oracle; 154 goldens; `wording_plain` ellipsis; **VS Code** `strip-markdown.js` + `webview.ts` / `webview-notify-core.js` before summarize |

## Gates at tip `3cb8e908` (product at `6a582a03` + parity lock) (this session)

- `cargo test --workspace`: exit 0, 412 suites, 0 FAILED
- `cargo xtask contract verify`: 285/285
- `cargo xtask contract mcp-verify`: 118/118
- `cargo xtask e2e`: 13/13
- `cargo xtask size-gate`: brotli 424020 ≤ 430000
- `cargo xtask lottie-scan`: 7 files, 0 failed
- `uv run python scripts/optimize_lottie.py --check`: 0
- `cargo fmt --all --check`: 0
- `clippy` on ui crates `-D warnings`: 0
- `cargo audit --no-yanked --deny warnings`: 0
- `dependency_audit.py --gate local`: PASS
- VS Code host suite (`run_vscode_host_tests.mjs`): **201 passing** (incl. R1127 Markdown summary case)
- `tests/test_r1127_vscode_strip_matches_web_oracle.py`: **10 passed** (shared+panel vs 154 goldens + source sync)
- diff-comb `--commit 6a582a03` / `92f715e5` (`effort low`): **No findings.**
- tools freshness: brand/minify/precompress/pseudo/i18n-types/PWA/red_team i18n: OK
- wasm32 clippy `-D warnings`: 0
- `sync_vscode_strip_markdown.py --check` + CI/pre-commit wiring: OK

## Intentional remaining differences vs parked Python harness

- No Python `WebFeedbackUI` static-serve class in assets tests (Rust static_routes covers serving).
- No Node VM harness for R1124 draw / R1126 `change_seen` behavioural suites; Rust unit/vector coverage replaces them.
- `ui_notify` goldens include R1126 `window_event` lines from sync (rewritten from Rust).
- VS Code panel loads shared `strip-markdown.js` (`AIIA_stripMarkdown`) before notify-core; CI `sync_vscode_strip_markdown.py --check` locks that file to the Web UI oracle. If the helper is missing, the panel omits the prompt (fail closed).

## Hard stops

- No push / tag / release without new authorization.
