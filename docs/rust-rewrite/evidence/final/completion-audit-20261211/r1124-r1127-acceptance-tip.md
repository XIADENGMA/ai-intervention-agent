# R1124–R1127 acceptance tip snapshot

Tip: `a383f281` (gates measured through `dc4d24db`; later docs/test commits included) on `rust-rewrite` (main fast-forwarded; **not pushed**).

## Product surface

| Slice | Tip evidence |
| --- | --- |
| R1124 six Lottie pool + pick/remember | `aiia-ui-lottie` `ANIMATION_URLS` + `pick_index`; VS Code `NO_CONTENT_LOTTIE_FILES` + `pickNoContentLottieIndex`; web↔vscode bytes match |
| R1125 optimize + freshness | `scripts/optimize_lottie.py`, pre-commit, `make ci` / `test.yml` `--check`; pytest optimizer + assets contracts |
| R1126 permission bar | template/CSS/locales; `permission.rs` render; light-theme action text white; **sync announces change once** |
| R1127 strip Markdown | host `strip_markdown_host` + wasm JS oracle; 154 goldens; `wording_plain` ellipsis |

## Gates at tip (this session)

- `cargo test --workspace`: exit 0, 412 suites, 0 FAILED
- `cargo xtask contract verify`: 285/285
- `cargo xtask contract mcp-verify`: 118/118
- e2e: 13/13
- size-gate: brotli 424020 ≤ 430000
- lottie-scan: 7 files, 0 failed
- `cargo fmt --check`: 0
- `clippy` on ui crates `-D warnings`: 0
- `cargo audit --no-yanked --deny warnings`: 0
- `dependency_audit.py --gate local`: PASS
- pytest R1125/R1126 source contracts: 138 passed

## Intentional remaining differences vs parked Python harness

- No Python `WebFeedbackUI` static-serve class in assets tests (Rust static_routes covers serving).
- No Node VM harness for R1124 draw / R1126 `change_seen` behavioural suites; Rust unit/vector coverage replaces them.
- `ui_notify` goldens now include R1126 `window_event` lines from sync (rewritten from Rust).

- diff-comb announce range (`effort low`): **No findings.**
- VS Code host tests: **201 passing** after pointing summary oracle at `dist/webview.js` (no `notification-manager.js`)

## Hard stops

- No push / tag / release without new authorization.
