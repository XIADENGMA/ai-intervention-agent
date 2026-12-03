# Brief CUT-SRC: remove the Python product and the hand-written page, and make the WASM page the page

Slice name: `cutover-src`. Branch: `rust-rewrite-cutover-src`.

This is the cutover of the product code. After this job the branch holds no Python product code and no hand-written page JavaScript. The Rust server serves the WebAssembly page, and the Rust tests and the contract replay run without Python. The oracle (the Python product) has done its work: every route, every MCP answer and every page behavior was recorded from it and proved on Rust. The recordings stay. The oracle itself goes, and a git tag keeps it reachable.

## Rules of this job that differ from the guide

- The rule "never edit the Python baseline" does not hold for the files that `docs/rust-rewrite/cutover/files.tsv` marks `remove`. Removing them is this job. Use `git rm`. For any other file, the guide holds.
- Do not touch `tests/**` except where a Rust or tool file in this job needs it, `pyproject.toml`, `uv.lock`, `MANIFEST.in`, `.github/**`, `Makefile`, `.pre-commit-config.yaml`, `scripts/**`, `docs/**` (other jobs own them: `cutover-ci`, `cutover-docs-1`, `cutover-docs-2`, and later `cutover-tests` and `cutover-pymeta`). The Python tests that import the removed package will fail after this job. That is expected, and `cutover-tests` handles them.
- Do not bump the version. Never push. Never `git commit --no-verify`.

## Step 0: keep the oracle reachable

Before any change: `git tag python-oracle-final` on the commit your branch starts from (the tip of `rust-rewrite` at the time; check that `git tag -l python-oracle-final` is empty first, and tag nothing else). A tag is local and is not pushed. Then check out the tag into a worktree outside the repository folder (`git worktree add /private/tmp/aiia-oracle python-oracle-final`) and keep it: you use it as the oracle for every comparison in this job. The oracle needs the Python virtual environment of the main checkout: `AIIA_ORACLE_PYTHON=/Users/xiadengma/Downloads/arch/ai-intervention-agent-rust/.venv/bin/python`. Do not run `uv sync` in any tree: it would change that environment.

## What to do

1. **Make every tool take the oracle from a path.** Today the contract harness (`crates/aiia-contract`, `xtask`), the e2e rig, the browser scripts (`tools/browser`, `tools/ui-dev/lib.mjs`), `tools/vscode-connect` and the recorders find the oracle in the checkout they run from. Add one variable, `AIIA_ORACLE_ROOT` (a folder that holds `src/ai_intervention_agent/` with Python code, and `static/` assets), and read it everywhere an oracle is started or read; default it to the repository root only when that root still holds `src/ai_intervention_agent/server.py`; otherwise fail with a message that says: `git worktree add /private/tmp/aiia-oracle python-oracle-final` and set `AIIA_ORACLE_ROOT`. Prove it before you delete anything: with `AIIA_ORACLE_ROOT=/private/tmp/aiia-oracle`, `cargo xtask contract verify` and one browser script still run.
2. **Remove the Python product.** Every row of `files.tsv` with class `python-product` (all `src/ai_intervention_agent/*.py`, `config_modules/`, `web_ui_routes/`, `__init__.py`, `py.typed` if present). Check `git ls-files src/ai_intervention_agent` afterwards: only `static/`, `icons/`, `sounds/` and `templates/` remain (the Rust server embeds them by path; do not move them).
3. **Remove the hand-written page JavaScript** and its generated copies (`.min.js`, `.js.br`, `.js.gz`, `.min.js.br`, `.min.js.gz`) as `files.tsv` says (classes `page-js-handwritten`, `page-js-generated` of removed sources). Keep the files it marks `keep`: `code-highlight`, `slash-commands`, `state`, `tri-state-panel*`, `notification-service-worker`, the vendored libraries (`marked`, `prism`, `tex-mml-chtml`, `lottie.min`, `prism-components/`, `input/`, `output/`) and the first 78 lines of `mathjax-loader.js` as `files.tsv` and `docs/rust-rewrite/frontend/slices.md` section 6 say (the loader below them moves to Rust: check that the Rust page already does that, and keep only what the page loads). The Rust static routes, the `static_js_encodings` scenario and `static_routes.rs` name removed files: point them at a kept file (`code-highlight.js` is the sample in `files.tsv`). Recorded goldens that name a removed file are edited by script, and each edit goes in the decision log with the reason (the scenario list shrinks; the answers of kept files stay byte for byte).
4. **Switch the page.** `src/ai_intervention_agent/templates/web_ui.html` loses the old script tags and the `wasm_ui` branch; the WASM loader becomes the page, and every id and class stays. `crates/ai-intervention-agent/src/assets/template.rs`, `web/wasm_ui.rs` and `web/routes/pages.rs` lose the switch. The server always serves the WASM page. When the WASM build is missing (a checkout that never ran `cargo xtask build-ui`), `GET /` answers a plain page that tells the reader to run it; check what the code does today and make it that. The `pages_index_*` goldens hold the old script tags and change: re-record them from the Rust server and read the diff, which may differ only in the script block; log it. `tools/golden/ui_template_switch.py` and its vectors stay as the record of the switch.
5. **The Rust side.** `rg -n "ai_intervention_agent|oracle|python" xtask crates -g '*.rs'` lists every place. Each is one of: a comment that tells where a rule came from (leave it; do not rewrite 120 files), a code path that starts or reads the oracle (step 1), a test that runs the Python product beside the Rust server as a peer (`e2e` `run_python` and similar): drop the Python peer and keep the Rust half of the story. The e2e rig must run with no Python at all: `cargo xtask e2e` with `AIIA_ORACLE_ROOT` unset and `python` off the `PATH`.
6. **The tools.** `tools/golden/**` (recorders) stays as the record of how the recordings were made. It cannot run in this tree. Add `tools/golden/README.md` that says how to run a recorder from the tag worktree. `tools/browser/**`, `tools/ui-dev/**`, `tools/vscode-connect/**`: every script that compares the old page with the new one keeps working when `AIIA_ORACLE_ROOT` is set (step 1); without it, a script that needs the oracle prints the message of step 1 and exits 0 with "skipped"; the scripts that need no oracle run on the Rust server alone. Update the READMEs of the folders.
7. **Static route and asset checks that read removed files.** `rg -n "static/js" crates xtask tools contract -g '!contract/golden/**' -g '!contract/vectors/**'`. `precompress_static.py` and `minify_assets.py` must still pass `--check` on what remains (run them: `uv run python scripts/precompress_static.py --check`, `uv run python scripts/minify_assets.py --check`; if they list a stale copy of a removed file, you forgot to remove it).
8. **Sweep.** `git grep -n "src/ai_intervention_agent/[a-z_]*\.py"` in `crates`, `xtask`, `tools` (not `tests`, not `docs`): each hit that is not a provenance comment is a dangling path; fix it. Run `python3 tools/cutover/run.py files-check` and fix every row it reports.

## Prove it

Run from the branch, with no Python on the path where the item says so:

- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace --no-fail-fast` (long: run it once at the end with `timeout 2700`; before that, narrower targets).
- `cargo xtask contract verify` and `cargo xtask contract mcp-verify`: all pass, pending lists empty, with `AIIA_ORACLE_ROOT` unset.
- `cargo xtask build-ui && cargo xtask size-gate` pass (the budget is 430,000 bytes; the page was 424,968 when this job began).
- `cargo xtask e2e` passes with `python` removed from the `PATH` (`PATH` with only the Rust toolchain and system tools).
- `tools/vscode-connect/run.sh` against the Rust server passes; run it without the oracle.
- One browser script in Chromium and WebKit against the Rust server alone (`tools/browser/s11_story.mjs`, then `s3_tabs.mjs`).
- `git ls-files | rg "\.py$"` lists only scripts, tools, tests and recorders; `git ls-files src | rg "\.py$"` lists nothing.

## Limits

Commit in small verified steps, at least once an hour (a step: one group of files with its fixes, so that the tree builds at each commit when you can manage it). Run each long command with `timeout`. The contract harness claims ports in `/private/tmp/aiia-contract-ports/`: do not delete that folder. Stop within 180 minutes: commit, then write the report, even if an item is open, and list each open item with the file and the reason. Log each choice with `AIIA_SLICE=cutover-src tools/decide.sh`.

## Report

Goal, what changed by step, the tag and the oracle worktree, the number of files removed (Python, JavaScript, generated copies), the goldens and scenarios edited and why, the checks you ran with their results, the findings, the branch and the last commit. Under 60 lines.
