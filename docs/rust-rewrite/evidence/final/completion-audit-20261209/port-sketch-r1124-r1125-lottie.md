# Port sketch: R1124 / R1125 empty-state Lottie set

Docs-only. Do not apply until an authorized merge of main WIP.

## Goals

- R1124: when the page has no tasks, draw one of six empty-state animations at open time, and never repeat the previous choice. Cover both the Web UI and the VS Code panel.
- R1125: keep the six animation files where the page expects them; `scripts/optimize_lottie.py` applies three lossless, idempotent steps and supports `--check`.

## Pack vs disk gap (important)

`docs/rust-rewrite/wip-main/main-wip.tar.gz` holds the R1124/R1125 **tests** and `optimize_lottie.py`, but **not** the five new Lottie JSON payloads. Those files currently sit as **untracked** files on the main worktree:

- `src/ai_intervention_agent/static/lottie/{checkmark,confetti,fireworks,shapes,windows}.json` (+ `.br` / `.gz`)
- `packages/vscode/lottie/` copies of the same names

(`hourglass.json` / `sprout.json` may already exist on the Rust tip; the WIP set adds the five names above.)

An authorized apply must copy assets from that worktree (or re-export them), then re-run `cargo xtask lottie-scan` before the Rust player loads any new file.

## Rust landing checks (when authorized)

1. Run `lottie-scan` on each new JSON. Fail closed if unsupported features appear and the page would load the file.
2. Wire empty-state playback so one of the six plays on open, with “not the previous one” selection matching the WIP tests.
3. Keep VS Code webview asset paths in sync with `static/lottie`.
4. Port or keep calling `optimize_lottie.py` if the release checklist still uses `--check` after cutover.
5. Re-measure `size-gate` / VS Code heavy-asset budget after the assets land.

## Evidence

- Test/script inventory: `r1124-r1125-lottie-surface.json`
- Current frozen Rust scan: `gate-recheck/ui-size-lottie.txt` (sprout supported; hourglass allowed unused)

## Backup now in-repo (docs only)

Copied to `docs/rust-rewrite/wip-main/untracked-lottie-backup/` with SHA-256
manifest `r1125-lottie-backup-manifest.json`.

Player scan of the five static JSON files: **all supported**, 0 failed
(`gate-recheck/lottie-scan-wip-backup.txt`). VS Code copies byte-match the
static JSON files.
