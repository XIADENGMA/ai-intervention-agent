# Gate recheck matrix (post-sign-off, docs-only period)

All rows below are rechecks after the product freeze at `d9ab5bc3`. They do not replace the full round-31 chain; they prove the frozen tree is still clean on this host.

| Check | Log | Result |
| --- | --- | --- |
| `cargo fmt --all -- --check` | `fmt-clippy.txt` | exit 0 |
| `cargo clippy --workspace --all-targets -- -D warnings` | `fmt-clippy.txt` | exit 0 |
| wasm32 clippy (workspace libs, host-only crates excluded) | `wasm-clippy-and-doc.txt` | exit 0 |
| host `cargo doc -D warnings` | `wasm-clippy-and-doc.txt` | exit 0 |
| wasm32 `cargo doc -D warnings` | `wasm-doc-and-ui-lib-tests.txt` | exit 0 |
| `aiia-ui` + `aiia-ui-lottie` lib tests | `wasm-doc-and-ui-lib-tests.txt` | 592 + 33 passed |
| leaf UI `cargo check` | `leaf-ui-check.txt` | exit 0 |
| `aiia-ui-core` + `aiia-types` lib tests | `ui-core-and-types-lib-tests.txt` | 223 + 19 passed |
| `aiia-ui-render` + `aiia-ui-web` lib tests | `audit-and-more-lib-tests.txt` | 11 + 51 passed |
| `cargo-audit` 0.23.0 `--no-yanked` | `cargo-audit-no-yanked.txt` | exit 0, 452 crates scanned, no vulns printed |
| `ai-intervention-agent` check + `aiia-contract` lib tests | `agent-check-and-contract-lib.txt` | check exit 0; 108 passed |
| `lottie-scan` + `build-ui` + `size-gate` | `lottie-build-ui-size-gate.txt` | all exit 0; brotli total 418803 / 430000 |
| fresh `build-ui` + `size-gate` + `lottie-scan` | `ui-size-lottie.txt` | all exit 0; brotli total 418803 / 430000; 2 Lottie files scanned, 0 failed |
| fresh `cargo audit --no-yanked` | `dependency-audit-noyanked.txt` | exit 0; 452 crates; no vulns |
| release build + agent lib tests | `release-build-and-agent-lib.txt` | build exit 0; 705 lib tests passed |
| `make dependency-audit` | `dependency-audit.txt` + `dependency-audit-notes.md` | npm PASS; full `cargo audit` exit 0 but yanked-timeout `error:` lines + 3 yanked serde warnings; see notes |
| `cargo test --workspace --lib` | `workspace-lib-tests.txt` | exit 0; 1742 passed across crates |
| serde 1.0.230 probe (throwaway worktree) | `serde-yank-probe/` | brotli 419636; page hashes change; not applied to tip |
| quick gate set (fmt/clippy/audit --no-yanked/size-gate/main) | `quick-gate-set.txt` | all exit 0 |
| `cargo test --workspace --doc` (exclude lottie probe) | `workspace-doc-tests.txt` | exit 0; no warning/error lines |
| host toolchain proxies | `host-toolchain-path.txt` | repaired to Homebrew libexec rustup |
| `check-main-untouched.sh` | re-run with each docs commit | 5/5 ok, `main` still `084c664f` / 83 paths |
| Windows-gnu clippy refresh | `windows-clippy-refresh.txt` | exit 0 |
| `cargo xtask contract verify` + `mcp-verify` | `contract-verify.txt` | 285 + 118 scenarios pass, 0 fail |
| fresh `cargo test --workspace --lib` | `workspace-lib-tests-refresh.txt` | exit 0; 1742 passed; 0 failed; 0 `warning:` / `error:` lines |
| `lottie-scan` on WIP five empty-state JSON (backup paths) | `lottie-scan-wip-backup.txt` | 5 scanned, 0 failed; all `supported` |
| crates.io yank check for serde 1.0.229/230 | `serde-cratesio-yank-check.json` | 1.0.229 yanked; 1.0.230 current and not yanked; still not applied |
| serde 1.0.230 applied (authorized) | `serde-bump-applied.txt` | lock updated; fmt/clippy/build-ui/size-gate/agent lib/`audit --no-yanked` exit 0; brotli 419636 |
| wasm clippy + host/wasm rustdoc refresh | `wasm-clippy-doc-refresh.txt` | all exit 0 |

When a new row is added in this folder, update this table in the same commit.
