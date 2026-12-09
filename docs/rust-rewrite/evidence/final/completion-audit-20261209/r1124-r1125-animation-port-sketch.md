# R1124 / R1125 no-task loops — port sketch (docs only)

Do not implement until the `main` WIP is committed.

## Product rule

Each time the no-task page opens (or the VS Code no-task block becomes visible), draw one of six loops: `sprout.json` plus the five optimized files. Never repeat the loop shown last when storage is available. If the drawn file fails to load on open, fall back to sprout, then the SVG. Dark mode inverts the new loops the same way as sprout.

## Behaviour locked by the R1124 / R1125 tests

1. URL order is sprout first, then the five names from `optimize_lottie.OPTIMIZED_NAMES`.
2. Storage key `aiia-no-task-animation` remembers the last draw so a reload does not repeat it.
3. Every index except the previous one is reachable; a previous outside the range is ignored.
4. VS Code keeps singular `data-no-content-lottie-json-url` and adds plural `data-no-content-lottie-json-urls`. Without the singular URL, nothing loads even if the plural list exists.
5. Web and VS Code copies of each JSON are byte-identical; `--check` proves the five optimized files are script output; shape-only / invertible colour constraints hold.

## Likely Rust landing zones

- `crates/aiia-ui/src/animations.rs` — replace the single-URL fetch with a draw + fetch of the chosen URL; keep board hooks.
- `aiia-ui-lottie::player::ANIMATION_URL` — either become a list builder or stop being the only name site.
- `src/ai_intervention_agent/static/lottie/` and `packages/vscode/lottie/` — add the five files (+ compress copies on the web side).
- `packages/vscode/webview.ts` / panel config — plural URL attribute.
- Bring `scripts/optimize_lottie.py` (or a Rust twin of `--check`) into the Rust tree’s gates if the assets live there.

## Verification after the port

1. Asset identity and optimize `--check`.
2. Draw unit tests for both hosts (no immediate repeat).
3. Failed load fallback path.
4. Page size / VSIX budget gates updated to the new totals.
