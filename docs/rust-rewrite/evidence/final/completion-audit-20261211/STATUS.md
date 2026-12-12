# Status — 2026-12-12 R1124–R1127 acceptance (live re-run)

**Gates tip:** `072286d5` on `rust-rewrite` / local `main` (FF). **Not pushed.**

This file records live gates after the F9 probe doctest warning fix.

## Product

R1124–R1127 are in the Rust/VS Code product tree. F7 is closed (`F7-CLOSED.md`).

F9 is closed on this tip: `aiia-lottie-probe` now ships `cdylib` + `rlib`, so `cargo test --workspace --doc` prints no cdylib warning. Regression: `tests/test_lottie_probe_doctest_has_no_cdylib_warning.py`.

## Gates (live this continuation)

All exit 0 unless noted:

- `make ci` on `072286d5`: exit 0
- pytest: **6683 passed**, 2 skipped, 1344 subtests
- contract 285; mcp 118
- size-gate brotli **424020 ≤ 430000**
- lottie-scan: **7 files, 0 failed**
- `cargo test --workspace --doc`: exit 0, **no `warning:` / `error:` lines**
- `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --document-private-items`: exit 0
- probe wasm build still writes `aiia_lottie_probe.wasm`
- wasm32 clippy `-D warnings` on the probe: exit 0
- earlier on `9102200f`: vscode-check 202 passing / 2 pending; VSIX ships `strip-markdown.js`; pre-commit Passed; vscode lint 0; actionlint 1.7.12 9/9
- `cargo audit --no-yanked`: exit 0
- diff-comb `--commit 072286d5`: **No findings**

## Open

- Human MCP 签收 to close the `/goal /check` goal
- Push / tag / release: hard stop until newly authorized
- F8: publish / version bump / first GitHub release dry-run (owner decision)
- F2: crates.io yanked-check timeouts on this Mac (known host noise; vuln proof is `--no-yanked`)
