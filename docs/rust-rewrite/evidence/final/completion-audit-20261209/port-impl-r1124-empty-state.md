# Implementation plan: R1124 empty-state animation pool (Rust)

Docs only. Do not change product code until authorized after the main WIP is committed (or deliberately skipped).

## Current Rust behaviour

- `crates/aiia-ui/src/animations.rs` loads a single sprout via `aiia_ui_lottie::player::ANIMATION_URL`.
- Comment in that file already says only `sprout.json` is in-tree; five more files were owner WIP.
- Player scan of the five WIP JSON files: all **supported** (`gate-recheck/lottie-scan-wip-backup.txt`).

## Target behaviour (from main WIP + R1124 tests)

1. URL list (sprout first):

```text
/static/lottie/sprout.json
/static/lottie/confetti.json
/static/lottie/fireworks.json
/static/lottie/shapes.json
/static/lottie/windows.json
/static/lottie/checkmark.json
```

2. Pick index with `_pickHourglassIndex(previous)`:

```js
// count < 2 → 0
// skip = previous in [0, count)
// index = floor(random * (skip ? count-1 : count))
// return skip && index >= previous ? index + 1 : index
```

3. Persist last URL in `localStorage` key `aiia-no-task-animation` (Web UI). VS Code panel keeps last index in memory only.
4. On fetch failure for a non-sprout pick, fall back to sprout (index 0) and do not treat that as a new “remembered” swap away from sprout incorrectly (see R1124 fallback tests).
5. Prefetch next candidate where the WIP page did.

## Proposed Rust landing zones

| Area | Change |
| --- | --- |
| `static/lottie/` | Copy five JSON (+ `.br`/`.gz`) from `docs/rust-rewrite/wip-main/untracked-lottie-backup/static/` |
| `aiia-ui-lottie` player / `ANIMATION_URL` | Either keep sprout as default constant and add a pool API, or replace single URL with `animation_urls()` |
| `aiia-ui` `animations.rs` | Implement pick + remember + fallback around `WebPlayer` init |
| `xtask lottie-scan` allowlist | Mark the five as page-loaded once wired |
| Tests | Port the pick-matrix cases from `test_no_task_animation_draw_r1124.py` into Rust unit tests (deterministic RNG injection) |

## Suggested authorize gates before coding

1. Main 83 WIP committed (or explicit abandon).
2. Explicit “port R1124 into rust-rewrite product tree” authorize.
3. After port: `lottie-scan`, `build-ui`, `size-gate`, UI animation tests, no warning/error in those logs.

## Assets ready now

Backup path: `docs/rust-rewrite/wip-main/untracked-lottie-backup/` (static + vscode byte-identical).
