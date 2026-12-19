# AI Intervention Agent · Makefile entry points
#
# Short names for the checks of the repository: `make lint`, `make test`, `make ci`.
# `make ci` runs the six jobs of `.github/workflows/test.yml`, in the same order.
# Every target starts an existing command (`cargo`, `cargo xtask`, `uv run`, `npm`) or a
# script under `scripts/`, so the Makefile has no logic of its own.
#
# Rules for editing this file:
#   - Recipes use TAB indentation (`.editorconfig` sets it). Spaces make `make`
#     stop with "missing separator".
#   - `.PHONY` lists every target, so a target runs even when a file has the same name.
#   - Keep the `ci` recipe and `.github/workflows/test.yml` in step: a contributor runs
#     locally what CI runs.
#
# Run `make` with no argument to print the help table (the same as `make help`).

.PHONY: help install install-hooks lock lint test ci vscode-check dependency-audit pre-commit release-check release-check-cve clean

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
	@echo "  make install-hooks     install pre-commit + pre-push + commit-msg git hooks"
	@echo "  make lock              lock the dependencies against pypi.org (after a change in pyproject.toml)"
	@echo "  make lint              cargo fmt + clippy, ruff format + check, ty type-check"
	@echo "                         it fixes the format; CI only checks"
	@echo "  make test              cargo test --workspace, then pytest (no i18n / minify gates)"
	@echo "  make ci                the six jobs of test.yml: fmt, clippy, ui, test, contract, tools"
	@echo "                         it writes no tracked file (build-ui fills an ignored folder)"
	@echo "                         needs the wasm tools and, for clippy, the Windows target and mingw-w64"
	@echo "  make vscode-check      VS Code extension test + VSIX build"
	@echo "  make dependency-audit  npm audit, cargo audit --no-yanked, then the yanked-crate check"
	@echo "  make pre-commit        run all pre-commit hooks against all files"
	@echo "  make release-check     verify <=3 unpushed v*.*.* tags before 'git push --follow-tags'"
	@echo "  make release-check-cve same as release-check, plus Dependabot CVE gate"
	@echo "                         (requires 'gh' CLI logged in; blocks on critical/high open alerts)"
	@echo "  make clean             remove generated build / lint artifacts and the cargo target"
	@echo ""
	@echo "Every target only starts commands and scripts. The Rust checks are cargo and"
	@echo "'cargo xtask'; the rest is in scripts/. See scripts/README.md for the index."

install:
	uv sync --frozen --all-groups

# Install the pre-commit, pre-push and commit-msg git hooks. The pre-push hooks run
# check_tag_push_safety.py, the scan for AI attribution and cargo clippy. The commit-msg hook
# (strip_ai_coauthors.py) removes the Co-authored-by lines of AI agents. Safe to run again
# after `make install`.
install-hooks:
	uv run --frozen pre-commit install --hook-type pre-commit --hook-type pre-push --hook-type commit-msg

# Lock the dependencies against pypi.org. Run it after a change to a dependency in
# `pyproject.toml`, then run `make install`. `env -u UV_FROZEN` lifts the freeze above for
# this one command. `--default-index` keeps a PyPI mirror in the uv config out of
# `uv.lock`: a plain `uv lock` under a mirror rewrites every URL of the lock.
lock:
	env -u UV_FROZEN uv lock --default-index https://pypi.org/simple

lint:
	cargo fmt --all
	cargo clippy --workspace --all-targets -- -D warnings
	uv run --frozen ruff format .
	uv run --frozen ruff check .
	uv run --frozen ty check .

test:
	cargo test --workspace --no-fail-fast
	uv run --frozen pytest -q

# The jobs of `.github/workflows/test.yml`. `ui` comes before `test` and `contract`: the binary
# embeds the page build while it compiles, and without one `GET /` answers 503, which fails the
# golden test of the server in `cargo test` too. It writes no tracked file; `build-ui` writes the
# ignored folder `crates/ai-intervention-agent/assets/wasm`.
# CI also runs `cargo xtask contract mcp-verify --slow` on `main`; run it by hand when needed.
# `build-ui` needs the wasm32 target, a `wasm-bindgen` CLI of the version in `Cargo.lock`
# and `wasm-opt` on the PATH.
# The clippy line and the `cargo doc` line with `--target wasm32-unknown-unknown` check the page
# crates: the host build reads none of the code behind `cfg(target_arch = "wasm32")` (the Lottie
# probe is empty on the host). `aiia-contract`, `ai-intervention-agent` and `xtask` do not build for
# wasm32, so those two lines exclude them, and `--lib` leaves out the tests, whose dev-dependencies
# do not build for wasm32 either. Both `cargo doc` lines deny warnings and include private items.
# The last clippy line checks the Windows target. It compiles and lints, and runs nothing. It
# needs the target (`rustup target add x86_64-pc-windows-gnu`) and a mingw-w64 C compiler on the
# PATH for the C part of `aws-lc` (Debian: `gcc-mingw-w64-x86-64`, macOS: `brew install mingw-w64`).
ci:
	@echo "==> fmt"
	cargo fmt --all --check
	@echo "==> clippy and rustdoc"
	cargo clippy --workspace --all-targets -- -D warnings
	cargo clippy --workspace --exclude ai-intervention-agent --exclude aiia-contract --exclude xtask --target wasm32-unknown-unknown --lib -- -D warnings
	RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --document-private-items
	RUSTDOCFLAGS="-D warnings" cargo doc --workspace --exclude ai-intervention-agent --exclude aiia-contract --exclude xtask --target wasm32-unknown-unknown --no-deps --document-private-items
	cargo clippy --workspace --all-targets --target x86_64-pc-windows-gnu -- -D warnings
	@echo "==> ui"
	cargo xtask build-ui
	cargo xtask size-gate
	cargo xtask lottie-scan
	@echo "==> test"
	cargo test --workspace --no-fail-fast
	@echo "==> contract"
	cargo xtask contract verify
	cargo xtask contract mcp-verify
	@echo "==> tools"
	uv sync --frozen --all-groups
	uv run --frozen ruff format --check .
	uv run --frozen ruff check .
	uv run --frozen ty check .
	uv run --frozen python scripts/check_i18n_locale_parity.py
	uv run --frozen python scripts/check_locales.py
	uv run --frozen python scripts/check_i18n_html_coverage.py
	uv run --frozen python scripts/check_i18n_js_no_cjk.py --scope all
	uv run --frozen python scripts/check_i18n_ts_no_cjk.py
	uv run --frozen python scripts/check_i18n_rs_no_cjk.py
	uv run --frozen python scripts/check_i18n_duplicate_values.py
	uv run --frozen python scripts/check_i18n_locale_shape.py
	uv run --frozen python scripts/check_i18n_orphan_keys.py
	uv run --frozen python scripts/check_i18n_param_signatures.py --strict
	uv run --frozen python scripts/check_brand_color_consistency.py --quiet
	uv run --frozen python scripts/gen_pseudo_locale.py --check
	uv run --frozen python scripts/gen_i18n_types.py --check
	uv run --frozen python scripts/optimize_lottie.py --check
	uv run --frozen python scripts/sync_vscode_strip_markdown.py --check
	uv run --frozen python scripts/minify_assets.py --check
	uv run --frozen python scripts/precompress_static.py --check
	uv run --frozen python scripts/generate_pwa_icons.py --check
	uv run --frozen python scripts/bump_version.py --check
	uv run --frozen python scripts/dependency_audit.py --gate pr
	node scripts/red_team_i18n_runtime.mjs --quiet
	uv run --frozen python scripts/strip_ai_coauthors.py --scan HEAD
	uv run --frozen pytest -q -o log_cli=false -n 4 --dist=loadfile

# Extension tests and the VSIX build, as `.github/workflows/vscode.yml` runs them.
# On Linux without a display, start it as `xvfb-run -a make vscode-check`.
vscode-check:
	npm run vscode:check

# npm audit, then RustSec on Cargo.lock, then the yanked check.
# cargo audit --no-yanked skips the index burst that prints timeout lines and still exits 0.
# scripts/yanked_crates.py reads the same registry, 8 crates at a time, and fails if a crate
# cannot be read or a locked version is yanked. cargo audit needs `cargo install cargo-audit --locked`.
dependency-audit:
	uv run --frozen python scripts/dependency_audit.py --gate local
	cargo audit --no-yanked
	uv run --frozen python scripts/yanked_crates.py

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
	cargo clean
	rm -rf dist
	rm -rf .coverage .coverage.* coverage.xml htmlcov
	rm -rf .ruff_cache .pytest_cache .mypy_cache .ty_cache
	rm -f packages/vscode/*.vsix
