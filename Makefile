# AI Intervention Agent · Makefile entry points
#
# Short names for the scripts under `scripts/`: `make test`, `make ci`, `make docs`.
# Every target runs an existing script, so the Makefile has no logic of its own.
#
# Rules for editing this file:
#   - Recipes use TAB indentation (`.editorconfig` sets it). Spaces make `make`
#     stop with "missing separator".
#   - `.PHONY` lists every target, so a target runs even when a file has the same name.
#
# Run `make` with no argument to print the help table (the same as `make help`).

.PHONY: help install install-hooks lock lint test ci coverage docs docs-check vscode-check dependency-audit pre-commit release-check release-check-cve clean

# Default goal: `make` with no argument prints the help table.
.DEFAULT_GOAL := help

# Every recipe leaves `uv.lock` as it is. A developer whose uv config sets a PyPI
# mirror as the default index would find the whole lock rewritten to mirror URLs.
# `--frozen` on a command does not reach the `uv` calls that a script makes, and this
# variable does. After a change to a dependency, run `make lock` first.
export UV_FROZEN := 1

help:
	@echo "AI Intervention Agent · Makefile entry points"
	@echo ""
	@echo "  make install           install dev deps via uv (--frozen --all-groups)"
	@echo "  make install-hooks     install pre-commit + pre-push git hooks"
	@echo "  make lock              lock the dependencies against pypi.org (after a change in pyproject.toml)"
	@echo "  make lint              ruff format + check + ty type-check"
	@echo "  make test              pytest only (no i18n / minify gates)"
	@echo "  make ci                local CI Gate (ruff, ty, i18n, brand color, API docs, version, minify, pytest, red-team)"
	@echo "                         it fixes the format and rebuilds the assets; CI only checks (ci_gate.py --ci)"
	@echo "  make coverage          local CI Gate + coverage XML / term-missing report"
	@echo "  make docs              regenerate docs/api/ + docs/api.zh-CN/ from Python source"
	@echo "  make docs-check        verify docs/api/ + docs/api.zh-CN/ are in sync (no writes)"
	@echo "  make vscode-check      local CI Gate + VS Code extension test + VSIX build"
	@echo "  make dependency-audit  pip-audit + npm audit with documented exception handling"
	@echo "  make pre-commit        run all pre-commit hooks against all files"
	@echo "  make release-check     verify <=3 unpushed v*.*.* tags before 'git push --follow-tags'"
	@echo "  make release-check-cve same as release-check, plus Dependabot CVE gate"
	@echo "                         (requires 'gh' CLI logged in; blocks on critical/high open alerts)"
	@echo "  make clean             remove generated build / coverage / lint artifacts"
	@echo ""
	@echo "Every target only calls scripts. The logic is in scripts/ci_gate.py and the"
	@echo "other scripts. See scripts/README.md for the index."

install:
	uv sync --frozen --all-groups

# Install the pre-commit and pre-push git hooks. The pre-push hook runs
# check_tag_push_safety.py. Safe to run again after `make install`.
install-hooks:
	uv run --frozen pre-commit install --hook-type pre-commit --hook-type pre-push

# Lock the dependencies against pypi.org. Run it after a change to a dependency in
# `pyproject.toml`, then run `make install`. `env -u UV_FROZEN` lifts the freeze above for
# this one command. `--default-index` keeps a PyPI mirror in the uv config out of
# `uv.lock`: a plain `uv lock` under a mirror rewrites every URL of the lock.
lock:
	env -u UV_FROZEN uv lock --default-index https://pypi.org/simple

lint:
	uv run --frozen ruff format .
	uv run --frozen ruff check .
	uv run --frozen ty check .

test:
	uv run --frozen pytest -q

ci:
	uv run --frozen python scripts/ci_gate.py

coverage:
	uv run --frozen python scripts/ci_gate.py --with-coverage

docs:
	uv run --frozen python scripts/generate_docs.py --lang en
	uv run --frozen python scripts/generate_docs.py --lang zh-CN

docs-check:
	uv run --frozen python scripts/generate_docs.py --lang en --check
	uv run --frozen python scripts/generate_docs.py --lang zh-CN --check

vscode-check:
	uv run --frozen python scripts/ci_gate.py --with-vscode

dependency-audit:
	uv run --frozen python scripts/dependency_audit.py --gate local

pre-commit:
	uv run --frozen pre-commit run --all-files

release-check:
	uv run --frozen python scripts/check_tag_push_safety.py

# Opt-in CVE gate: the same tag-count check, plus open Dependabot alerts of
# critical or high severity block the release. Needs a logged-in `gh` CLI.
# The default `release-check` target stays unchanged.
release-check-cve:
	uv run --frozen python scripts/check_tag_push_safety.py --check-cve

clean:
	rm -rf build dist *.egg-info
	rm -rf .coverage .coverage.* coverage.xml htmlcov
	rm -rf .ruff_cache .pytest_cache .mypy_cache .ty_cache
	rm -f packages/vscode/*.vsix
