# Brief CUT-TESTS: the Python tests after the cutover (half A and half B)

Slice names: `cutover-tests-a` (branch `rust-rewrite-cutover-tests-a`) and `cutover-tests-b` (branch `rust-rewrite-cutover-tests-b`). One brief, two jobs. Your prompt names your half.

The product is Rust. The job `cutover-src` removed the Python product and the hand-written page JavaScript. The folder `tests/` still holds 1,154 Python test files that were written for that product. Rust holds the behavior now, and the contract (goldens, vectors, scenarios, Rust tests and browser scripts) locks it. This job brings the files of your half to what the repository needs after the cutover: tests that lock removed code go, tests of files that stay run, and tests that guard both keep their guard with a changed subject.

The oracle is not lost. The tag `python-oracle-final` holds the Python product and all of `tests/`. `git show python-oracle-final:tests/<file>` reads a removed file, and `git checkout python-oracle-final -- tests/<file>` brings it back. Removing a file is therefore cheap to undo, and a wrong removal is the only costly mistake. The judgments that decide what goes were made by reading docstrings, test names and evidence names, and the cutover report counts about 1 wrong row in 10. This job exists to catch those rows before the files go.

## Your half

Half A is `tests/test_0*.py` to `tests/test_m*.py` (589 files). Half B is `tests/test_n*.py` to `tests/test_z*.py` (565 files). The files `tests/__init__.py`, `tests/conftest.py` and `tests/data/**` belong to no half: do not touch them. The lead made `conftest.py` import without the product package, and a later job trims it.

## Tools

- `python3 tools/cutover/tests_plan.py --half a|b` prints one line per file: file, cases, class, fate, status, covered_by, notes. Options: `--fate`, `--status`, `--guess` (rows whose note says `guess`), `--summary`.
- `python3 tools/cutover/check_evidence.py` checks that the evidence names exist in the tree.
- `python3 tools/cutover/tests_done.py --half a|b` checks your record against the plan and the tree.
- The tables: `docs/rust-rewrite/cutover/tests.tsv`, `judgments.tsv`, `README.md` (values of fate and status). The evidence lives in `contract/scenarios`, `contract/mcp`, `contract/vectors`, `crates/*/tests`, `crates/*/src` and `tools/browser`. A vector file holds the recorded cases of a Python run in `contract/vectors/<name>.json[.gz]`. The recorders that made them are `tools/golden/vectors/<name>.py` and `tools/golden/js/<name>.mjs`, and they name the Python tests they stand for in their docstrings.

Run pytest with `"$AIIA_ORACLE_PYTHON" -m pytest -q -n 4 --dist=loadfile <files>` (the Python of the main checkout's environment; it has pytest and xdist; never run `uv sync`). `pytest.ini` turns every warning into an error. Run the files of your half that remain in groups of about 150 files.

## What the plan says for each file

Look at `fate` and `status` of the file in `tests_plan.py`.

| fate | status | what to do |
| --- | --- | --- |
| `drop-with-python`, `drop-with-js` | `covered` or `n/a` | Remove after the evidence check below. |
| `port-to-rust` | `covered` | Remove after the evidence check below. The Rust lock replaces it. |
| `port-to-rust` | `partial` or `gap` | Do not remove. Record it as `open` and name it in your report. The lead decides (three files are known). |
| `keep` | any | Leave. Run it. |
| `rewrite` | any | Change it, as the section "Rewrite rows" says. |

`git rm` removes a file. Never use `rm` inside the repository.

## The evidence check before a removal

A removed file must have every behavior that it checks locked somewhere that stays, or it must check nothing that the port has to keep.

1. Every removal row whose note says `guess` (`tests_plan.py --half X --guess`): read the Python test in full, read the evidence it names (the cases of the vector, the scenario, the Rust test or the browser row), and decide for each test function whether a lock exists. All locked: remove. Some not locked: keep the file, record `open`, and write in the reason what is missing (name the test functions). Do not decide from the names.
2. A sample of the rest. Draw it with `python3 -c "import random,subprocess; ..."` and the seed 21 for half A and 22 for half B: 15 rows with status `covered` and 10 rows with status `n/a` among the removal rows without `guess`. Read each test and its evidence in the same way. For `n/a` rows the claim is that the test locks no behavior that the port must keep (a source form check, a Python import rule, a test of another test): look for a behavior that hides in it (an HTTP answer, a text that the user sees, a file format, a limit).
3. Report the miss rate of the sample (rows whose claim was wrong, over rows read). When more than 2 of the 25 are wrong, widen the check before you remove anything more: read every row of the same class and area as the wrong ones.
4. For each wrong row, keep the file, record `open` and say what is missing. Do not build the missing lock in this job. The lead reads the list and sends it back to a gap worker.

## Rewrite rows

`rewrite` means the test stays with a changed subject. The note of the row says why. The patterns:

- **Mixed file** (the note says "the panel half stays", "the page half goes", "the Python half goes"): the file tests two things and one of them is gone. Delete the tests, classes and helpers of the half that is gone, keep the other half. Action `split`. The file must pass and must keep its assertions.
- **Retarget**: the test reads a file, a route or a format that changed. Point it at what replaced it: `pyproject.toml` becomes `Cargo.toml` (the version source), `static/js/*.js` becomes `crates/aiia-ui*/src/**/*.rs` for page logic, the Flask client has no replacement and the route half is a check against `contract/routes.json` or a recorded scenario (read the file to see which). Action `rewritten`.
- **Keep the idea**: a guard whose rule is still true for the repository (every selector of the CSS must match a class that code sets, and the code now includes Rust; a doc guard must skip `docs/rust-rewrite/`; the CI must run each generator with `--check`) is rewritten so that it checks the new layout. Action `rewritten`.
- **Gone for good**: the rule has no meaning without the product (a limit of a Python function, a Flask header). Remove it with the reason in the record and in the decision log.

Rules for every rewrite: never weaken an assertion to make a test pass. When a kept test fails because the world changed, fix its subject and say in the record what the subject was and is. A test that fails for a reason you cannot explain stays failing, is recorded `open`, and goes in the report.

## Kept rows

Run every `keep` file of your half. A kept file that imports the removed package (these four had imports in the first scan: `test_pytest_9_1_compat_r763.py`, `test_pytest_default_run_is_quiet.py`, `test_vscode_settings_dialog_r900.py`, `test_zhtw_locales_no_simplified_chars_r737.py`; read which are yours) is judged one by one: the import may be a path or a docstring, or the test may need a rewrite or a removal. Say which.

## The record

Write `docs/rust-rewrite/cutover/tests-done-a.tsv` (half A) or `tests-done-b.tsv` (half B), with a header line and one row per file of your half, the columns separated by tabs:

`file`, `action` (`removed`, `kept`, `rewritten`, `split`, `open`), `reason`, `cases_after` (the number of cases that pytest collects for the file now, `0` for a removed file).

`reason` is empty for `kept`. For `removed` it names the evidence (`vector:NAME`, `scenario:NAME`, `rust:PATH`, `browser:ROW`) or the rule (`n/a: source form check`). For `rewritten`, `split` and `open` it says what changed or what is missing. Write the rows as you go, and run `python3 tools/cutover/tests_done.py --half X` often: it must exit 0 at the end. It lists the rows that differ from the plan; each one needs a reason that a reviewer can accept.

Log each choice that is not obvious with `AIIA_SLICE=<your slice> tools/decide.sh`.

## What this job does not touch

`tests/__init__.py`, `tests/conftest.py`, `tests/data/**`, the other half, `crates/**`, `contract/**`, `xtask/**`, `tools/**`, `packages/**`, `docs/**` (except your record and your decision log), `.github/**`, `scripts/**`, `Makefile`, `pyproject.toml`, `uv.lock`, `pytest.ini`, `src/**`, `CHANGELOG.md`.

A kept test that fails because of a file that you do not own is a finding: record `open` with the reason, and put it in the report.

## Prove it

- `python3 tools/cutover/tests_done.py --half X` exits 0.
- `python3 tools/cutover/check_evidence.py` exits 0 (nothing you did makes an evidence name dangle).
- Every remaining file of your half passes: `"$AIIA_ORACLE_PYTHON" -m pytest -q -n 4 --dist=loadfile` over them, in groups. Report the number of passed cases and the number of files before and after.
- `git status` is clean and the pre-commit hooks pass.

## Limits

Commit in batches, at least every 45 minutes (a batch: a class of removals, or one group of rewrites, with the rows of the record for those files). A hook that rewrites a file makes the first commit fail: add the files again and commit again. Never `git commit --no-verify`, never push, do not bump the version. Stop within 150 minutes: commit, then write the report, even if rows are open.

## Report

Goal, your half, the counts by action and by fate (removed, kept, rewritten, split, open), the evidence check (the `guess` rows read and their result, the sample size, the misses, the miss rate), each rewritten or split file with what changed, each open row with the reason, the pytest result before and after, the findings about files you do not own, the branch and the last commit. Under 60 lines.
