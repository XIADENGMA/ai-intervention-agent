# Brief W24: cutover inventory and test triage

Slice name: `cutover-inventory`. Branch: `rust-rewrite-cutover-inventory`.

This is a research slice. You write no Rust. You write documents and small scripts that produce them. The lead uses your output to decide what to remove at the cutover, which Python tests still lock behavior that the Rust port has not proven, and which docs and CI jobs to rewrite.

## Background

The cutover is the last step of the rewrite. After the contract is green, the lead removes the Python backend and the hand-written JavaScript from the branch and updates build, CI, docs and packaging. Section 3 of `docs/rust-rewrite/PLAN.md` says which dev scripts stay: scripts that serve the front-end assets (i18n checks, minify) stay at first, and scripts that serve Python go with Python. Section "契约细节" of the plan says the Python tests have about 23,800 cases and that many lock edge behavior, so every edge that no recorded vector or scenario covers must be on a gap list.

Decisions already made (do not reopen them): the VS Code extension host code stays TypeScript and its webview JS stays as it is. The files in `docs/rust-rewrite/frontend/slices.md` section 6 stay JavaScript. Publishing is deferred, so a release workflow gets a note "deferred" and no replacement.

## Rules for this slice

- Read-only on everything except `docs/rust-rewrite/cutover/` and `tools/cutover/`. Do not edit the Python baseline, the tests, the CI files or the docs you review.
- Run `pytest` only with `--collect-only`. Do not run the full test suite. Do not run the CI gate.
- Use `PYTHONPATH=src` and the oracle Python from the worker guide for scripts that import the product code.
- A claim in a table must come from a command or a file you read. When you guess, write `guess` in the notes column.
- Follow the prose rules of the worker guide for the `.md` files. The `.tsv` files hold short phrases.
- Commit in small units on your branch. Do not use `--no-verify`.

## Deliverables

All paths below are under `docs/rust-rewrite/cutover/`.

### 1. `tests.tsv`

One row per file under `tests/` (all depths). Columns, tab separated, with a header row:

| Column | Meaning |
| --- | --- |
| `file` | Path relative to the repo root. |
| `cases` | Number of test cases that `pytest --collect-only -q` lists for the file. `0` when pytest does not collect it. |
| `class` | One of `backend-http`, `backend-mcp`, `backend-logic`, `frontend-js-logic`, `frontend-js-text`, `assets`, `vscode`, `scripts`, `packaging-ci-docs`, `meta`, `other`. |
| `subject` | The Python module, route, script, JS file or asset that the test targets. Use the shortest name that is still unique. |
| `fate` | One of `drop-with-python`, `drop-with-js`, `keep`, `port-to-rust`, `rewrite`. |
| `covered_by` | A contract scenario, a vector file, a Rust test file or `none`. Join several with `;`. |
| `status` | `covered`, `partial`, `gap` or `n/a`. |
| `notes` | One short phrase. For `gap` and `partial`, say which behavior is not covered. |

Class rules.

- `backend-http`: the test calls a Flask route or the web server (test client or real port).
- `backend-mcp`: the test drives the MCP server, a tool or a resource.
- `backend-logic`: the test imports a product module and calls it without HTTP or MCP.
- `frontend-js-logic`: the test runs JavaScript (node, jsdom, a `vm` context).
- `frontend-js-text`: the test reads a JS, CSS or HTML file as text and asserts on the text.
- `assets`: the test checks locales, icons, Lottie files, fonts, pre-compressed copies, minified copies.
- `vscode`: the test targets `packages/vscode/`.
- `scripts`: the test targets a file under `scripts/` or `tools/`.
- `packaging-ci-docs`: the test checks `pyproject.toml`, workflows, docs, the changelog, the Makefile.
- `meta`: the test checks other tests or the test setup.

Fate rules.

- `drop-with-python`: the behavior belongs to the Python backend and the Rust port replaces it. The test goes when Python goes. Use this only when `status` is `covered`, or when you list the missing behavior under `gap`.
- `drop-with-js`: the behavior belongs to the hand-written page JavaScript that the WASM page replaces.
- `keep`: the test still makes sense after the cutover without changes (assets, VS Code, scripts that stay).
- `port-to-rust`: the test locks behavior that the Rust port must keep, and no recorded vector or scenario covers it. This is the gap list in test form.
- `rewrite`: the test checks something that stays but its subject changes (for example a doc check that must read Cargo metadata instead of `pyproject.toml`).

How to fill `covered_by`. The recorded evidence lives in `contract/scenarios/`, `contract/golden/`, `contract/mcp/`, `contract/vectors/` and the replay tests in `crates/*/tests/`. Match by subject. A vector named `config_*` covers the config module only for the inputs it records, so compare the cases, not the names. Read the vector recorder under `tools/golden/` when the name is not enough. When a test locks a path that the vectors skip (a platform branch, an error text, a limit), the status is `partial` or `gap`.

### 2. `gaps.md`

The `port-to-rust` rows of `tests.tsv`, grouped by area (config, tasks, notify, mcp, web core, uploads, system routes, service, skills, pages). For each area: the count of cases locked and not covered, then a table of the files with the behavior in one line each, most cases first. End with the 20 gaps that you would close first and why. This file is the work list for the next recording round.

### 3. `files.tsv`

One row per path pattern for everything that is not under `tests/`. Columns: `pattern`, `class`, `action`, `reason`, `replacement`.

- `action` is one of `remove`, `keep`, `rewrite`, `generate`, `defer`.
- Cover at least: `src/ai_intervention_agent/*.py`, the templates, the static JS (split by file into hand-written, vendored, keep-for-VS-Code and service worker, from `frontend/inventory.md` and `frontend/slices.md` section 6), the static CSS, fonts, icons, sounds, locales, Lottie files, the pre-compressed `.br` and `.gz` and `.min.*` copies, `scripts/*`, `tools/*`, `packages/vscode/**` (by sub-path), `docs/**` (by sub-path), `.github/**`, `Makefile`, `pyproject.toml`, `uv.lock`, `MANIFEST.in`, `package.json`, `package-lock.json`, `pytest.ini`, `.pre-commit-config.yaml`, `config.toml.default`, `CHANGELOG.md`, `CITATION.cff`, the READMEs.
- For every script under `scripts/`, say what it checks, whether it reads Python product code, hand-written JS, or only assets, and its fate. Say which Rust replacement fits (`cargo xtask <name>`, a Rust test, or none).

### 4. `ci.md`

For each workflow in `.github/workflows/`, for the pre-commit hooks and for each stage of `scripts/ci_gate.py`: what it checks, what it needs (Python, Node, uv, the Python package), its fate at the cutover (`remove`, `keep`, `replace`, `defer`) and the replacement command. End with a proposed list of the jobs of the new `test.yml`: `cargo fmt --check`, clippy, `cargo test --workspace`, `cargo xtask build-ui` plus `size-gate`, contract verify, MCP verify, asset checks that stay, the VS Code job. Check each proposed command by reading the xtask source or running it with `--help`. Do not run a build.

### 5. `docs.md`

For each user-facing doc (`README.md`, `README.zh-CN.md`, `docs/**/*.md`, `packages/vscode/README*`, `CHANGELOG.md` is excluded): the line numbers and the text of every statement that the cutover makes false. Look for Python, `uv`, `uvx`, `pip`, `pyproject`, `src/ai_intervention_agent`, `.py` names, hand-written JS file names, `pytest`, `ruff`, and install commands. Per statement: what to write instead, in one line. Group the statements by file. Count them at the top.

### 6. `tools/cutover/`

Keep the scripts that produce the tables, so that the lead can rerun them after more slices merge. One entry point, `tools/cutover/run.py`, regenerates what can be generated (case counts, class guesses from imports and file reads, coverage by subject match). The human judgment (fate, status, notes) lives in a separate file that the script reads and does not overwrite, for example `docs/rust-rewrite/cutover/judgments.tsv` keyed by `file`.

## Method hints

- Collect once: `pytest --collect-only -q tests` gives `file::name` lines. Count per file in a script.
- Classify by what the file imports and opens, with an AST pass: `import ai_intervention_agent...`, `from ai_intervention_agent...`, `subprocess` calls to `node`, `open(...)` or `read_text` of paths under `static/`, `scripts/`, `packages/vscode/`, `docs/`, `.github/`, `pyproject.toml`.
- Names help: the tests carry release tags like `r452` and subject words.
- Read the first 40 lines and the test names of each file that the script cannot place. There are about 1,150 files, and a script should place most.
- Spot-check 30 rows by reading the test. Report the miss rate in `tests.tsv`'s sibling `README.md` (one paragraph).
- For coverage, build an index of the evidence: scenario names, golden request paths, vector file names, replay test file names and their `module` or `subject` words. Match tests to the index by route path, function name or module name. Then read the borderline cases.

## Out of scope

- Writing scenarios, vectors or Rust code for the gaps. The lead decides which gaps to close.
- Removing any file.
- Changing CI.

## Hand back

Your final message follows the report format of the worker guide (Goal, What changed, Verification, Quirks, Open questions, Branch and last commit). Put these numbers under "Verification": the file count per class, the case count per class, the count of `gap` and `partial` rows with their case totals, and the spot-check miss rate.
