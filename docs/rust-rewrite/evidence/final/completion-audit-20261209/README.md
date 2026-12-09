# Completion audit at `3084a5f5`

This folder records a post-sign-off check of the rust-rewrite goal. The commands below were run at `3084a5f5`. The commit that adds this folder is docs-only. It does not replace the full verification at `d9ab5bc3`. It proves that the branch state still holds, that product code is unchanged since that verification, and that the residual record gaps found after sign-off were closed.

## Commands run here

| Command | Result file | Result |
| --- | --- | --- |
| `tools/check-main-untouched.sh` | `check-main-untouched.txt` | 5 of 5 ok; `main` still `084c664f` |
| `git diff --name-only d9ab5bc3 HEAD -- crates src contract xtask Cargo.toml Cargo.lock rust-toolchain.toml packaging tools` | `product-paths-since-d9ab5bc3.txt` | empty |
| `git rev-list --count d9ab5bc3..HEAD -- docs` then the same for product paths | `commit-counts.txt` | 16 docs commits, 0 product commits |
| `uv run --frozen pytest -q tests/test_rewrite_audit_has_no_repeated_prose.py tests/test_rust_rewrite_evidence_is_tracked.py` | `guards.txt` | 11 passed |

## PLAN criteria map

| Criterion | Verdict | Evidence used |
| --- | --- | --- |
| 1 Branch / `main` untouched | pass | `check-main-untouched.txt`; clean worktree at `3084a5f5` |
| 2 Build / clippy / tests | pass by ancestry | full chain at `d9ab5bc3` in `../round31/`; Mac gates at `9ea28e9a` in `../head-mac-9ea28e9a/`; native arm64 in `../linux-arm64-native-20261209/` |
| 3 No Python at runtime | pass by ancestry | round-31 Q02 / e2e with no usable Python on PATH |
| 4 MCP | pass by ancestry | round-31 Q09 (`mcp-verify --slow` 122/122) |
| 5 HTTP contract | pass by ancestry | round-31 Q07 (285/285) |
| 6 SSE contract | pass by ancestry | covered by the contract replay and browser smoke of round 31 |
| 7 Config / task files | pass by ancestry | contract and workspace tests of round 31 |
| 8 Process coordination | pass by ancestry | workspace tests of round 31 |
| 9 Frontend / browsers | pass by ancestry | round-31 three-engine browser smoke in `../product-review31/browser-smoke/` |
| 10 Cutover / packaging / VS Code connect | pass by ancestry | round-31 Q12, Q14, Q15 and earlier vscode-connect evidence |
| 11 Records and sign-off | pass | `../../decisions.tsv` rows from `2026-12-09T16:46:11Z`; Attention section of `../product-review31/README.md`; this folder |

## Residual notes kept open on purpose

- The toolchain pin stays at `1.100.1` by maintainer interim decision. See `q1-toolchain-brief.md`.
- Audit list item 2 (merge timing for the 83-path `main` WIP) has prep notes only: `merge-prep-main-wip.md` and `port-checklist-main-wip.md`. The live text patch, the eight untracked tests/scripts, and the five Lottie pairs still match. The `main` worktree was not changed.
- `owner-decisions-status.md` summarizes audit list items 1–20 after sign-off.
- `main-wip-commit-plan.md` is a dry-run split for the 83-path `main` WIP. It was not executed.
- `RETURN-BRIEF.md` is the short note to read first on return.
- `verify-commands.md` lists the copy-paste checks that re-prove the verification without touching `main`.
- `port-checklist-main-wip.md` now includes a concrete file map on this tree (still read-only until the WIP is committed).
- `freshness-recheck.txt` is a timestamped re-run of the product-delta and main-untouched checks after the return brief.
- `gap-analysis-main-wip.md` compares the packed R1124–R1127 WIP to the signed-off Rust tree (read-only).
- `gate-recheck/fmt-clippy.txt` is a host fmt + clippy `-D warnings` recheck (exit 0, no warning/error lines).
- `gate-recheck/wasm-clippy-and-doc.txt` is wasm32 clippy + host `cargo doc -D warnings` (both exit 0, no warning/error lines).
- `gate-recheck/wasm-doc-and-ui-lib-tests.txt` is wasm32 rustdoc plus `aiia-ui` / `aiia-ui-lottie` lib tests (625 passed, exit 0).
- `gate-recheck/host-toolchain-path.txt` records the broken `~/.cargo/bin` proxies and the toolchain `PATH` workaround.
- `main-wip-commit-plan.md` now includes an exact tracked-path assignment table from the packed patch.
- The full 31-stage Mac chain was not re-run at `3084a5f5`. Product paths are unchanged since `d9ab5bc3`, so the code proof stays that earlier chain plus the later Mac and native Linux arm64 docs-only rechecks.
- `r1127-plain-text-port-sketch.md` is a docs-only port sketch for plain notification bodies.
- `gate-recheck/leaf-ui-check.txt` is `cargo check` on the leaf UI crates (exit 0).
- `r1124-r1125-animation-port-sketch.md` is a docs-only port sketch for the six no-task loops.
- `r1126-permission-bar-port-sketch.md` is a docs-only port sketch for the header permission bar.
- `gate-recheck/host-toolchain-path.txt` now records the repaired `~/.cargo/bin/rustup` target.
- `INDEX.md` is the short reading order for this folder.
- `r1127-fixture-index.md` lists the R1127 test method names for later golden ports.
- `gate-recheck/ui-core-and-types-lib-tests.txt` is `aiia-ui-core` + `aiia-types` lib tests (242 passed).
- `gate-recheck/cargo-audit-no-yanked.txt` is `cargo-audit` 0.23.0 `--no-yanked` on the frozen lock (exit 0).
- `gate-recheck/audit-and-more-lib-tests.txt` holds `aiia-ui-render` 11 + `aiia-ui-web` 51 lib tests (and notes the earlier missing-audit attempt).
- `gate-recheck/MATRIX.md` is the one-page matrix of post-sign-off host gate rechecks.
- `gate-recheck/agent-check-and-contract-lib.txt` is product-crate check + `aiia-contract` 108 lib tests.
- `gate-recheck/lottie-build-ui-size-gate.txt` is lottie-scan + build-ui + size-gate (brotli 418803 ≤ 430000).
- `gate-recheck/release-build-and-agent-lib.txt` is `cargo build --release --locked` for the agent plus 705 lib tests.
- `gate-recheck/windows-clippy.txt` is Windows-gnu workspace clippy after installing mingw (exit 0).
- `gate-recheck/dependency-audit.txt` / `dependency-audit-notes.md` cover npm PASS and the yanked-serde / yanked-timeout noise on full `cargo audit`.
- `serde-yank-bump-playbook.md` is the authorized-only plan to clear yanked serde 1.0.229.
- `freshness-recheck-2.txt` is a later product-freeze / main-untouched stamp.
- `verify-commands.md` now includes PATH and a host gate quick set.
- `open-findings.md` lists open verification findings with severity/confidence.
- `gate-recheck/workspace-lib-tests.txt` is `cargo test --workspace --lib` (1742 passed).
- `r1127-golden-extract.json` holds 154 stripMarkdown input/expected rows extracted from the packed R1127 test (docs-only oracle for the Rust port).
- `r1124-animation-pool.json` lists the six no-task loop names/URLs and draw rules from the packed R1124/R1125 sources.
- `r1126-permission-bar-contract.json` captures the R1126 bar DOM/i18n/event contract from the packed tests.
- `gate-recheck/serde-yank-probe/` measures a throwaway serde 1.0.230 bump: brotli +833 to 419636; the page script and `app_bg.wasm` change; tip unchanged.
- `gate-recheck/quick-gate-set.txt` is a later fmt/clippy/`cargo audit --no-yanked`/size-gate/main-untouched stamp (all exit 0).
- `STATUS.md` is a one-page snapshot of done vs waiting-on-authorize items.
- `gate-recheck/workspace-doc-tests.txt` is workspace doctests excluding `aiia-lottie-probe` (avoids the cdylib doc-test warning).
- `INVENTORY.md` lists every file currently in this completion-audit folder.
- `freshness-recheck-3.txt` is another product-freeze / main-untouched stamp after the inventory commit.
