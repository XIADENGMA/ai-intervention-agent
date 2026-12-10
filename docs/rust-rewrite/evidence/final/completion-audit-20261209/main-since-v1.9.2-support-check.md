# Support check: main commits since `v1.9.2` vs `rust-rewrite`

Checked on 2026-12-10. Docs only.

## Scope

- **Last released tag**: `v1.9.2`
- **main tip**: `084c664f`
- **rust-rewrite tip**: run `git rev-parse --short rust-rewrite`
- **Question**: are commits on `main` after `v1.9.2` present / behaviourally supported on `rust-rewrite`?

## Git containment

| Check | Result |
| --- | --- |
| Commits `v1.9.2..main` | **24** |
| Missing from `rust-rewrite` ancestry | **0** |
| `main` is ancestor of `rust-rewrite` | **yes** (merge-base = `084c664f`) |
| `origin/main` is ancestor of `rust-rewrite` | **yes** |

Every **committed** change on local `main` since `v1.9.2` is already in the `rust-rewrite` history line.

## Product commits (behaviour spot-check)

| Commit | Subject | Rust support evidence |
| --- | --- | --- |
| `02fe0105` | code block >12k chars without colors | `aiia_ui_core::prism::MAX_CODE_CHARS = 12_000` + tests |
| `0c866a5f` / `5960dba2` / `3e63edbd` | more Prism languages / vscode colors | `prism.rs` COMPONENTS include nginx, toml, diff, jsonc→json, zsh→bash; vscode panel uses same highlight path |
| `084c664f` | vscode light-theme readable code | `packages/vscode/webview.css` **byte-identical** to main `HEAD` (sha `5f529305703f43ff…`) including `body.vscode-light .markdown-content pre` rules |
| `5aaca474` | bad log `ts_unix` must not drop recent-logs | `mcp/server_info.rs::entry_time` + `an_entry_without_a_finite_time_sorts_first` |
| `6abeee93` | Windows busy config save retried | `tests/config_atomic_write.rs` Windows busy/retry suite (codes 32/5/33) |

## Tooling / docs / Python-ecosystem commits

Examples: ruff/ty bumps, GitHub Actions, npm advisory pins, Python 3.15 matrix, README test counts, tomlkit test tweaks.

These are **in history** on `rust-rewrite`. Many are Python/CI-specific; the Rust product path uses its own fmt/clippy/xtask/CI. They are not open product-feature gaps for the Rust binary.

## Explicitly out of this “commits” check

The **83 uncommitted** main WIP paths (R1124–R1127 empty-state Lottie, permission bar, notification Markdown strip) are **not** commits since `v1.9.2`. They are **not** product-supported on `rust-rewrite` yet (port plans exist).

## Verdict

- **Committed** main work since `v1.9.2`: git-contained and product-relevant items spot-checked as supported on `rust-rewrite`.
- **Uncommitted** main WIP: still a separate gap until authorized commit + Rust port.
