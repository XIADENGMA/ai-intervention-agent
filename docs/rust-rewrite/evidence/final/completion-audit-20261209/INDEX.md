# Completion audit index

Start here if you only want the short path: [`RETURN-BRIEF.md`](RETURN-BRIEF.md).

## Status

- Technical rust-rewrite goal: signed off; product frozen since `d9ab5bc3`.
- `main` worktree: still `084c664f` with 83 WIP paths; not committed in this audit.
- Recommended next owner action: Accept verification and stop, unless authorizing the `main` WIP commit.

## Read order

1. `RETURN-BRIEF.md` / `STATUS.md` — verdict
2. `verify-commands.md` / `open-findings.md` — copy-paste re-proof
3. `owner-decisions-status.md` — audit list 1–20 after sign-off
4. `gap-analysis-main-wip.md` — what the WIP still adds vs Rust
5. `main-wip-commit-plan.md` — only if authorizing commits on `main`
6. Port sketches — only after that commit exists:
   - `r1124-r1125-animation-port-sketch.md`
   - `r1126-permission-bar-port-sketch.md`
   - `r1127-plain-text-port-sketch.md`
   - `r1127-fixture-index.md`
   - `port-checklist-main-wip.md`

## Gate recheck folder

`gate-recheck/MATRIX.md` summarizes host rechecks. `gate-recheck/` also holds fmt/clippy/doc/test logs and the host toolchain repair note. All recorded checks in this audit exited 0 with no `warning:` / `error:` lines in the gate logs.
- `land-rust-rewrite-on-main.md` — how to FF main onto rust-rewrite
- `main-wip-commit-slices.md` — proposed commit groups for the 83 WIP (not applied)
- `port-impl-r1124-empty-state.md` — Rust implementation plan for the six-animation pool
- `main-wip-commit-dry-run.sh` — prints commit plan; does not modify main
- `port-impl-r1126-permission-bar.md` — Rust plan for the permission bar
- `port-impl-r1127-markdown-strip.md` — Rust plan for notification plain text
- `main-since-v1.9.2-support-check.md` — main commits since last release vs rust support
