# Open findings from the completion verification (coverage dump)

Severity and confidence are for triage. Nothing here was applied to product code without authorize.

| ID | Finding | Severity | Confidence | Status |
| --- | --- | --- | --- | --- |
| F1 | `serde` / `serde_core` / `serde_derive` 1.0.229 are yanked; full `cargo audit` prints 3 allowed warnings | medium | high | **Closed on rust-rewrite tip**: bumped to 1.0.230 (`Cargo.lock`). Post-bump brotli 419636; gates green. See `serde-bump-applied.txt` |
| F2 | Full `cargo audit` on this Mac prints many `error: couldn't check if the package is yanked` timeout lines while still exiting 0 | low (noise) | high | Known host/proxy behaviour; use `cargo audit --no-yanked` for clean vuln proof (`cargo-audit-no-yanked.txt`) |
| F3 | `make dependency-audit` needs `npm` on PATH; default shell without fnm fails with `FileNotFoundError: npm` | low | high | Documented in `verify-commands.md`; passes when fnm npm is on PATH |
| F4 | Windows-gnu clippy needs `x86_64-w64-mingw32-gcc`; was missing, now installed via Homebrew `mingw-w64` | low (env) | high | Fixed on this Mac; `windows-clippy.txt` and `windows-clippy-refresh.txt` exit 0 |
| F5 | `~/.cargo/bin/rustup` was a broken symlink; cargo proxies failed | medium (env) | high | Repaired to Homebrew libexec rustup; see `host-toolchain-path.txt` |
| F6 | `main` still has 83 uncommitted WIP paths at `084c664f` | medium (process) | high | **Handled 2026-12-10**: WIP committed on `wip/main-r1124-r1127` (`7bf56720`); `main` FF to rust-rewrite (`a0051da2`). Port of R1124–R1127 into Rust still open (F7) |
| F7 | R1124–R1127 not ported into Rust | medium (product gap vs main WIP) | high | Expected until F6 lands. Pack gap closed for evidence: assets backed up under `docs/rust-rewrite/wip-main/untracked-lottie-backup/`; player scan all supported. Still not in product tree |
| F8 | Publish / version bump / first GitHub release dry-run still open (audit items 3, 12) | medium | high | Owner decision; not started |
| F9 | `cargo test --workspace --doc` warns that `aiia-lottie-probe` (cdylib) cannot run doc tests | low | high | Noise from cargo; exclude the probe for a clean doc-test run (`workspace-doc-tests.txt`) |

## Closed for this verification

- Technical rust-rewrite goal signed off; product frozen since `d9ab5bc3`.
- Host fmt/clippy/doc/UI lib tests/agent release build/size-gate/lottie-scan/Windows clippy/`cargo audit --no-yanked`/workspace doctests (probe excluded) all recorded green in `gate-recheck/MATRIX.md`.
