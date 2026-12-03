# Brief CUT-OPEN-A: close the open rows of half A

Slice name: `cutover-open-a`. Branch: `rust-rewrite-cutover-open-a`. The second job of this kind is `cutover-open-b` (half B). It runs at the same time in another worktree and touches other files.

The tests jobs `cutover-tests-a` and `cutover-tests-b` are merged. Their records `docs/rust-rewrite/cutover/tests-done-a.tsv` and `tests-done-b.tsv` hold rows with the action `open`. An open row is a Python test file that stays in `tests/` because the Rust side lacks a lock for what it checks, or because the file reads something that is gone. Seven rows are open in half A. This job closes six of them. The seventh, `tests/test_declared_dependencies_match_imports_r870.py`, belongs to the job `cutover-pymeta` (it fails because `pyproject.toml` still declares the dependencies of the Python product). Leave it.

## The six rows

Each row says what is missing. Read the Python test in full (`git show python-oracle-final:tests/<file>` shows the original; the file in your tree may already be cut), then read the evidence it names.

1. `tests/test_config_docs_inline_parity.py`, `tests/test_config_docs_range_parity.py`, `tests/test_default_config_range_parity.py`. They check that the numbers in the docs and in the comments of `config.toml.default` match the clamp bounds of the config models. They fail at collection because the Python models are gone. The bounds now live in the Rust config model (`crates/ai-intervention-agent/src/config/`). `contract/vectors/config_sections.json.gz` holds per-field probe cases (a value of -1 and a huge value give the lower and the upper bound), but the fields that allow zero need a rule. Decide where the check lives. A Rust integration test that reads `config.toml.default` and the pages under `docs/` from the repository root and compares them with the bounds of the model is the preferred form, because it needs no Python. The facts to keep are the ones that the three Python files lock: read each case.
2. `tests/test_diagnostics_docs_say_what_exists_r1085.py`. The key tables of `docs/mcp_tools*` must match the answer of `aiia://server/info`. It fails at collection on the removed server module and the Flask client. The recorded answer is `contract/mcp/golden/mcp_resources_read_info.json` (replace its `<number>` placeholders before `json.loads`), and the resource description is in `mcp_resources_list.json`. The callers scan and the OpenAPI text check need Rust targets or a reasoned `n/a`.
3. `tests/test_docs_say_what_the_code_does.py`. 223 cases, 92 fail. The record counts 68 that read removed code, 19 that show a docs mismatch and 5 others. Split the file per fact. A fact about the Rust server is checked against the Rust sources, `contract/routes.json` or a golden file. A docs mismatch is a docs fix when the doc is wrong about the Rust server, and a test fix when the test expects an old word. A fact about removed code goes with a reason in the record.
4. `tests/test_i18n_orphan_keys.py`. One case fails: the strict run of `scripts/check_i18n_orphan_keys.py` exits 1 because six web locale keys have no user in the code or in Rust: `settings.resetCancelled`, `settings.resetFeedbackCancelled`, `shortcuts.notifyBody`, `shortcuts.notifyTitle`, `shortcuts.submitFeedback`, `status.waiting`. The locale files are pinned by vectors. Check who reads each key (the page crates, the service worker, the VS Code panel). A key that nothing reads is dead: either list it in the allowlist of the script with a comment that says why it stays, or delete it from every locale file and run the generators that must stay fresh (`scripts/gen_pseudo_locale.py`, `scripts/precompress_static.py`, `scripts/gen_i18n_types.py`, `scripts/minify_assets.py`, each with `--check` afterwards) and re-record the vectors that pin the locale files. Take the smaller change and say why.

## What the record wants

For each row, one of these outcomes, written into `docs/rust-rewrite/cutover/tests-done-a.tsv` (the row is changed in place; the columns are `file`, `action`, `reason`, `cases_after`):

- `removed`: the Rust side now locks every case that matters, and the reason names the evidence (`rust:PATH`, `vector:NAME`, `scenario:NAME`, `mcp:NAME`) or the rule (`n/a: ...`).
- `rewritten` or `split`: the Python file stays with a new subject, and the reason says what it checked before and what it checks now.
- `open`: only when a case needs a decision that is not yours. Say what the decision is. An open row is the last resort.

Never weaken an assertion to make a test pass. A test that fails for a reason you cannot explain stays failing and stays open.

## Proof of each new lock

For every new Rust test, vector case or scenario, break the rule it locks on purpose (change the number, the word or the branch in the code or in the file under test), run the test and see it fail, then restore the file with `git checkout -- <file>`. A lock that you did not see fail is not counted. Write the list of mutations in your decision log.

## Files you may change

`tests/` files of your six rows, new Rust tests under `crates/*/tests/`, unit tests in Rust modules, new scenarios, goldens and vectors under `contract/` and `tools/golden/` (record from the oracle: `AIIA_ORACLE_ROOT` and `AIIA_ORACLE_PYTHON`), `docs/**` where a page states something false about the Rust server (never `CHANGELOG.md`), `scripts/check_i18n_orphan_keys.py` and the locale files for row 4, `docs/rust-rewrite/cutover/tests-done-a.tsv`, your decision log.

Do not change `pyproject.toml`, `uv.lock`, `tests/conftest.py`, `tests/data/**`, `.pre-commit-config.yaml`, `.github/**`, `Makefile`, `xtask/**`, the product code of the server crates (a bug that a new test finds goes into your report, with the test that shows it; fix it only when the fix is a few lines and the test proves it), or anything of half B.

## The ty hook

The pre-commit hook `ty-check` runs `ty check .` over the whole repository. It cannot pass until the jobs `cutover-open-b` and `cutover-pymeta` land, because open files of both halves and `tests/conftest.py` still import the removed package. Commit with `SKIP=ty-check git commit ...`. That skips this one hook. It is not `--no-verify`, and every other hook must pass. Before each commit run `ty check <each .py file you changed>` with `/Users/xiadengma/Downloads/arch/ai-intervention-agent-rust/.venv/bin/ty` and make sure it prints no diagnostic for those files.

## Prove it

- `python3 tools/cutover/tests_done.py --half a` exits 0, and `python3 tools/cutover/check_evidence.py` exits 0.
- Every Python file of your six rows that remains passes: `"$AIIA_ORACLE_PYTHON" -m pytest -q -p no:cacheprovider <files>`. Then run the whole half: `"$AIIA_ORACLE_PYTHON" -m pytest -q -n 4 --dist=loadfile -p no:cacheprovider tests/test_[0-9a-m]*.py`. The only failures that may remain are the ones of `test_declared_dependencies_match_imports_r870.py`.
- `cargo fmt --all -- --check`, `cargo clippy -p <each crate you touched> --all-targets -- -D warnings`, and the new Rust tests pass.
- `git status` is clean after your last commit.

## Limits

Commit in small verified units, at least every 45 minutes. Never `git push`, never switch branches, never run `uv sync`, do not bump the version, never `git commit --no-verify`. Log each choice that is not obvious with `AIIA_SLICE=cutover-open-a tools/decide.sh`. Stop within 120 minutes: commit, then write the report, even if a row is still open.

## Report

Goal, each row with its outcome and the evidence, each new lock with its mutation, each docs fix, the pytest result of the half before and after, findings about the product code or about files you do not own, the branch and the last commit. Under 60 lines.
