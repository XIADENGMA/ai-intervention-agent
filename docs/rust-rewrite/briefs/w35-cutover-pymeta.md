# Brief CUT-PYMETA: shrink the Python project to the tools stack

Slice name: `cutover-pymeta`. Branch: `rust-rewrite-cutover-pymeta`.

The product is Rust and the Python product code is gone (job `cutover-src`). Python stays as a tools stack: the scripts that `files.tsv` marks `keep`, the pytest files that `tests.tsv` marks `keep` and `rewrite`, `ruff` and `ty`. The files that describe Python packaging still describe the old package. This job brings them down to what the tools stack needs. It runs after `cutover-src`, `cutover-ci` and `cutover-tests` are merged.

## Input

`docs/rust-rewrite/cutover/files.tsv` rows for `pyproject.toml`, `uv.lock`, `MANIFEST.in`, `pytest.ini`, `.pre-commit-config.yaml`, `.gitignore`, `.gitattributes`. `docs/rust-rewrite/cutover/ci.md` (premises and the `tools` job). The imports of what stays: `rg -h "^(import|from) " scripts tests tools --glob '*.py' | sort | uniq -c | sort -rn` shows which third-party packages the kept scripts and tests need.

## What to do

1. `pyproject.toml`: keep a tools-only project. Remove the runtime dependencies of the Python product (`fastmcp`, `mcp`, `flask*`, `httpx`, `platformdirs`, `pydantic`, `plyer`, `psutil`, `tomlkit`, `zeroconf`, `loguru`, `flasgger`) unless a kept script or test imports one (check each with the `rg` above; `brotli`, `rcssmin`, `rjsmin`, `pillow` or similar may stay for the asset scripts). Remove the build backend, the wheel and sdist tables, the `project.scripts` entry (the binary is the Rust one), the classifiers that name Flask and Python versions as a product claim, the `mypy` and `coverage` tables for the removed package. Keep the tool tables that the stay-behind tools read (`ruff`, `ty`, `pytest` options if they live here) and trim their paths to what exists. Keep `name` and `version` so that `scripts/bump_version.py` and the version checks keep one number in every file (read how `cutover-ci` rewrote `bump_version.py` first). Decide whether `requires-python` stays; log it.
2. `uv.lock`: regenerate with `uv lock` against the public index (the lock must not name a private index: `tests/test_ci_gate_keeps_the_lock_r1112.py::TestTheCommittedLockIsPublic` or its successor checks it). Then `uv sync --frozen --all-groups` in a throwaway environment (`UV_PROJECT_ENVIRONMENT=/private/tmp/aiia-tools-venv`, never the `.venv` of the main checkout: that environment holds the packages of the oracle that the tag worktree needs) and run `uv run pytest -q -n 4 --dist=loadfile`, `uv run ruff check .`, `uv run ruff format --check .`, `uv run ty check .` in it.
3. `MANIFEST.in`: `git rm`. `pytest.ini`: keep, and trim what refers to removed paths. `.gitignore` and `.gitattributes`: remove entries for build outputs of the Python package that no longer exist; keep the rest.
4. `.pre-commit-config.yaml`: the `uv run --frozen` hooks must work with the new lock. `ty-check` must not fail on `tools/golden/**` (the recorders import the removed package and cannot be resolved): exclude that folder in the `ty` configuration, with a comment. Run `uv run pre-commit run --all-files` and fix what is yours.
5. `.github/workflows/test.yml` (`tools` job) and the `Makefile` name `uv sync --frozen --all-groups`: check that they still match.
6. `tests/conftest.py` and `tests/data/`: the tests jobs left them (the lead only made `conftest.py` import without the package). Trim `conftest.py` to the fixtures that a remaining test uses (`rg -n "<fixture name>" tests` for each one; an autouse fixture stays only when a remaining test needs what it resets), and `git rm` each file under `tests/data/` that no remaining test reads. Keep `tests/__init__.py` while a kept test imports by package. Check the result with the full run of step 2.
7. `docs/rust-rewrite/cutover/tests-done-a.tsv` and `tests-done-b.tsv` hold what the tests jobs did. Run `python3 tools/cutover/tests_done.py --half a` and `--half b`: both must exit 0. List every row that the checker prints as differing from the plan in your report, with the reason column of the row.

## Prove it

The commands of step 2 pass in the throwaway environment. `uv run pre-commit run --all-files` passes. `python3 tools/cutover/run.py files-check` passes. `cargo xtask contract verify` and `cargo test --workspace --no-fail-fast` are not affected: run `cargo fmt --all --check` only.

## Rules

Read `docs/rust-rewrite/worker-guide.md`. Never run `uv sync` against the `.venv` of the main checkout or of any worker tree. Never `git commit --no-verify`. Never push. Do not bump the version. Log each choice with `AIIA_SLICE=cutover-pymeta tools/decide.sh`. Commit in small verified steps. Stop within 90 minutes: commit, then write the report with each open item and its reason.

## Report

Goal, the dependencies removed and kept (each kept one with the file that needs it), the lock result, the check results, the branch and the last commit. Under 40 lines.
