# CI inventory for the cutover

This file lists every workflow, every pre-commit hook and every stage of `scripts/ci_gate.py`. For each it says what the check does, what it needs, and what happens to it at the cutover. It ends with the jobs that the new `test.yml` should hold.

Fates are `remove` (the check goes away), `keep` (it stays as it is), `replace` (a different check takes over) and `defer` (it waits for the release work).

## Premises

- The Rust binary needs no Python and no Node at run time. `cargo xtask contract verify` and `mcp-verify` replay recorded goldens against it, so they need neither.
- Python stays as a tools stack. The scripts marked `keep` in `files.tsv` and the pytest files marked `keep` or `rewrite` in `tests.tsv` still need Python 3.11 or newer and pytest. `minify_assets.py` needs rcssmin and rjsmin, and `precompress_static.py` needs brotli.
- `uv.lock` and `pyproject.toml` shrink to a tools-only project. That is a guess about the smallest change, and `uv` stays the runner for it.
- `crates/ai-intervention-agent/assets/wasm/` is git-ignored. `cargo xtask build-ui` has to run before a release build, because the binary embeds that folder.
- The release workflow is deferred. It gets no replacement here.
- PLAN section 3 item 2 names `cargo xtask build`. `xtask` has no `build` subcommand. Use `cargo build --release --package ai-intervention-agent`.
- `contract/pending.txt` lists 11 scenarios that the Rust server may still fail. `verify` passes while they are pending. The cutover needs the list empty.

## Workflows

| Workflow | What it checks | Needs | Fate | Replacement |
| --- | --- | --- | --- | --- |
| `test.yml` | Runs on push to `main` and `develop` and on pull requests to `main`. Runs `ci_gate.py --ci` on Python 3.11 to 3.15. The 3.11 cell also checks the version (`bump_version.py --check`), audits dependencies (`dependency_audit.py --gate pr`), adds coverage and uploads `coverage.xml`. The file records 27 minutes for the 3.11 cell. | Python 3.11 to 3.15, uv 0.11.9, Node 24, the Python package | replace | The jobs at the end of this file. |
| `vscode.yml` | Lints, tests (under xvfb on Linux) and packages the extension on ubuntu and macOS. Runs when `packages/vscode/**`, the two Node scripts, `package.json`, `package-lock.json` or the workflow change. | Node 24, npm | keep | none |
| `release.yml` | On a tag: version check, `ci_gate.py --ci`, `uv build`, `twine check`, `npm ci`, `dependency_audit.py --gate release`, `vscode:check`. Then publishes to PyPI, makes the GitHub release with attestations, and publishes to Open VSX. | Python, uv, twine, Node, xvfb, PyPI and Open VSX secrets | defer | none (deferred) |
| `bump_version.yml` | Manual. Runs `bump_version.py <version>` and `--check`, then commits and pushes. | Python, uv | remove | none. Deleted on 2026-12-19: it never ran, and `main` refuses a push made with the token of a run (`docs/workflow.md`). The version is bumped by hand with `scripts/bump_version.py`. |
| `codeql.yml` | CodeQL on `python` and `javascript-typescript` for push, pull request and a weekly run. | none | replace | Analyse `rust` and `javascript-typescript`. Whether the pinned action supports `rust` is a guess. |
| `dependency-review.yml` | Reviews the dependency diff of a pull request. | GitHub dependency graph | keep | none |
| `latest-deps.yml` | Weekly. `uv sync --upgrade`, runs pytest, and checks that the installed versions did not change during the run. | Python, uv | remove | none |
| `scorecard.yml` | OSSF Scorecard on a weekly run, on push and on branch protection changes. | none | keep | none |
| `actionlint.yml` | Lints the workflow files on push and pull request. | none | keep | none |
| `rustsec-audit.yml` | Added on the Rust branch (commit `b189878f`). Runs `cargo-audit audit` on `Cargo.lock` every day at 03:17 UTC, on a pull request or a push to `main` that changes `Cargo.lock`, `.cargo/audit.toml` or the workflow, and by hand. Only a vulnerability fails it. | `cargo-audit` 0.23.0 through `taiki-e/install-action`, `RUSTUP_TOOLCHAIN=stable` | keep | none. It has not run on GitHub yet. A scheduled run starts only after a merge into the default branch. |

`.github/dependabot.yml` is not a workflow. It watches `pip`, `npm` and `github-actions`. Add `cargo`.

## Pre-commit hooks

`.pre-commit-config.yaml` holds 27 hooks. Every local hook runs through `uv run --frozen`.

| Hook | What it checks | Needs | Fate | Replacement |
| --- | --- | --- | --- | --- |
| `ruff` | Lints Python and fixes what it can. | ruff | keep | none. It sees only the Python that stays. |
| `ruff-format` | Formats Python. | ruff | keep | none |
| `trailing-whitespace` | Trailing blanks outside `.min.js` and `.min.css`. | none | keep | none |
| `end-of-file-fixer` | Final newline outside `.min.js` and `.min.css`. | none | keep | none |
| `check-yaml` | YAML syntax. | none | keep | none |
| `check-json` | JSON syntax, except `.jsonc` and `jsconfig.json`. | none | keep | none |
| `check-toml` | TOML syntax of every `.toml` file, `Cargo.toml` included. | none | keep | none |
| `check-merge-conflict` | Conflict markers. | none | keep | none |
| `check-added-large-files` | Files over 500 KB, except the animation of the offline page (`src/ai_intervention_agent/static/lottie/overview.json`, 1.8 MB). | none | keep | none |
| `mixed-line-ending` | Forces LF. | none | keep | none |
| `debug-statements` | `breakpoint()` and `pdb` calls in Python. | none | keep | none |
| `check-shebang-scripts-are-executable` | A file with a shebang has the executable bit. | none | keep | none |
| `check-executables-have-shebangs` | An executable file has a shebang. | none | keep | none |
| `check-brand-color-consistency` | Counts hard-coded iOS blue values in the CSS files against a baseline. | Python | keep | none |
| `check-css-quote-consistency` | Quote style in `main.css` and `tri-state-panel.css`. | Python | keep | none |
| `check-tag-push-safety` | Before a push: at most 3 unpushed `v*.*.*` tags. | Python, git | keep | none |
| `check-changelog-diff-scope` | A staged change to `CHANGELOG.md` edits at most 100 lines of released sections. | Python, git | keep | none |
| `check-changelog-inline-code-style` | No double-backtick inline code in `CHANGELOG.md`. | Python | keep | none |
| `check-uv-lock-is-public` | Runs `TestTheCommittedLockIsPublic` of `tests/test_ci_gate_keeps_the_lock_r1112.py` when `uv.lock` changes. | Python, pytest | keep | none. The rest of that file goes with `ci_gate.py`. |
| `ty-check` | `ty check .` over all Python when a `.py` file changes. | ty | keep | none. Kept tests that import the removed package fail it, so remove the `drop-with-python` tests first. |
| `check-static-precompress-fresh` | `.br` and `.gz` copies match their sources. | Python, brotli | keep | none |
| `check-static-minified-fresh` | `.min.js` and `.min.css` match their sources. | Python, rcssmin, rjsmin | keep | none |
| `check-i18n-types-fresh` | `packages/vscode/i18n-keys.d.ts` matches `locales/en.json`. | Python | keep | none |
| `check-pseudo-locale-fresh` | The pseudo locale matches the real ones. | Python | keep | none |
| `check-generated-docs-en-fresh` | `docs/api/` matches the Python docstrings. | Python, the Python package | remove | none. `generate_docs.py` and `docs/api/` go. |
| `check-generated-docs-zh-fresh` | `docs/api.zh-CN/` matches the Python docstrings. | Python, the Python package | remove | none |
| `check-pwa-icons-fresh` | PNG and ICO icons match the SVG sources. | Python | keep | none |

Proposed new hooks, both local with `language: system` and `pass_filenames: false`:

- `cargo fmt --all --check` for files that match `\.rs$`.
- `cargo clippy --workspace --all-targets -- -D warnings` in the `pre-push` stage.

## Stages of `scripts/ci_gate.py`

The gate runs the stages in this order. `--ci` makes `ruff format` check only, and makes the minify and precompress stages check only. It also sets `UV_FROZEN=1`. `--skip-version-check` drops stage 19. `--with-vscode` adds stage 24.

| Stage | Command | What it checks | Needs | Fate | Replacement |
| --- | --- | --- | --- | --- | --- |
| 1 | `uv sync --all-groups` (`--frozen` with `--ci`) | Installs the locked Python dependencies. | uv | keep | The tools job runs `uv sync --frozen --all-groups`. |
| 2 | `ruff format` (`--check` with `--ci`) | Python formatting. | ruff | keep | The tools job. |
| 3 | `ruff check .` | Python lint. | ruff | keep | The tools job. |
| 4 | `ty check .` | Python types. | ty | keep | The tools job. |
| 5 | `check_i18n_locale_parity.py` | All locale files of one directory hold the same keys, value types and `{{name}}` placeholders. | Python | keep | The tools job. |
| 6 | `check_locales.py` | Key sets of the web and extension locales, and the `aiia.*` keys across them. | Python | keep | The tools job. |
| 7 | `check_i18n_html_coverage.py` | No hard-coded CJK text or attribute value in the templates. | Python | keep | The tools job. |
| 8 | `check_i18n_js_no_cjk.py --scope all` | No CJK text in the kept page JavaScript and in the extension. | Python | keep | The tools job. The Rust page needs its own scan, which is not written. |
| 9 | `check_i18n_ts_no_cjk.py` | No CJK text in the extension TypeScript. | Python | keep | The tools job. |
| 10 | `check_i18n_duplicate_values.py` | Lists identical string values held by several keys. Warns only. | Python | keep | The tools job. |
| 11 | `gen_pseudo_locale.py --check` | The pseudo locale is current. | Python | keep | The tools job. |
| 12 | `check_i18n_orphan_keys.py` | Lists locale keys that no code uses. Prints warnings and exits 0. | Python | replace | Rewrite it to scan `crates/aiia-ui*/src`. |
| 13 | `gen_i18n_types.py --check` | The extension key types are current. | Python | keep | The tools job. |
| 14 | `check_i18n_param_signatures.py --strict` | `{param}` names of a key match its call sites. | Python | replace | Rewrite it to scan `crates/aiia-ui*/src`. |
| 15 | `check_i18n_locale_shape.py` | Each locale is an object tree with string leaves. | Python | keep | The tools job. |
| 16 | `check_brand_color_consistency.py --quiet` | Hard-coded iOS blue values in CSS stay within a baseline. | Python | keep | The tools job. |
| 17 | `generate_docs.py --lang en --check` | `docs/api/` is current. | Python, the Python package | remove | none |
| 18 | `generate_docs.py --lang zh-CN --check` | `docs/api.zh-CN/` is current. | Python, the Python package | remove | none |
| 19 | `bump_version.py --check` | One version in every file that names it. | Python | keep | The tools job. The script gains `Cargo.toml`. |
| 20 | `minify_assets.py` (`--check` with `--ci`) | `.min.js` and `.min.css` are current. | Python, rcssmin, rjsmin | keep | The tools job. |
| 21 | `precompress_static.py` (`--check` with `--ci`) | `.br` and `.gz` are current. | Python, brotli | keep | The tools job. |
| 22 | `pytest -q -o log_cli=false -n 4 --dist=loadfile` (adds `--cov` with `--with-coverage`) | The pytest suite, 23,918 cases today. | Python, pytest, pytest-xdist | replace | The Rust jobs run the work of the `drop-with-python` files. The tools job runs the kept files. |
| 23 | `node scripts/red_team_i18n_runtime.mjs --quiet` (through `fnm` if `node` is missing) | Runs the web and the extension `i18n.js` in a Node VM. | Node | replace | Rewrite it for the extension `i18n.js` only. |
| 24 | `npm run vscode:check` (under `xvfb-run` on Linux without `DISPLAY`) | Extension tests and VSIX build. | Node, npm, xvfb | keep | `vscode.yml`. |

Stage 22 splits after the cutover. The Rust jobs take the work of the `drop-with-python` files. The kept pytest files run in the tools job. Their list is the `keep` and `rewrite` rows of `tests.tsv`.

## Makefile targets

| Target | Today | Fate | Replacement |
| --- | --- | --- | --- |
| `install` | `uv sync --frozen --all-groups` | keep | none, for the tools stack |
| `install-hooks` | `pre-commit install` for commit and push | keep | none |
| `lock` | `uv lock` against pypi.org | keep | none |
| `lint` | `ruff format`, `ruff check`, `ty check` | replace | add `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` |
| `test` | `pytest -q` | replace | `cargo test --workspace`, plus `pytest -q` for the kept files |
| `ci` | `ci_gate.py` | replace | the jobs below, as a script or a target list |
| `coverage` | `ci_gate.py --with-coverage` | remove | none |
| `docs`, `docs-check` | `generate_docs.py` | remove | none |
| `vscode-check` | `ci_gate.py --with-vscode` | replace | `npm run vscode:check` |
| `dependency-audit` | `dependency_audit.py --gate local` | defer | `cargo audit` follows the script in the recipe (commit `f8b35c68`). `release.yml` and `rustsec-audit.yml` run it too (`docs/security/dependency-audit.md`). |
| `pre-commit` | all hooks | keep | none |
| `release-check`, `release-check-cve` | `check_tag_push_safety.py` | keep | none |
| `clean` | removes Python build, coverage and lint caches | replace | add `cargo clean` |

## Proposed jobs for the new `test.yml`

Keep the triggers, the concurrency group, the `paths-ignore` rule and the permissions of the current file. Do not put `docs/**` or `**/*.md` into `paths-ignore`, because the docs guard tests run in the tools job. Pin every action by hash as the current file does.

1. `fmt` runs `cargo fmt --all --check`. The worker guide lists it in the definition of done.
2. `clippy` runs `cargo clippy --workspace --all-targets -- -D warnings`. PLAN section 3 item 2 names it. This is the plan from before the jobs existed. `.github/workflows/test.yml` is what runs. Its `clippy` job also runs clippy for the wasm32 target, rustdoc for the host and for wasm32 with warnings denied, and clippy for the Windows target (`evidence/final/product-review25/README.md`).
3. `test` runs `cargo test --workspace`. PLAN section 3 item 2 names it. The three jobs above can share one runner and one cache. Start with `ubuntu-latest`. Adding `macos-latest` and `windows-latest` is a guess, because the tests were never run there in this inventory.
4. `contract` runs `cargo xtask contract verify`, then `cargo xtask contract mcp-verify`. Both commands are defined in `xtask/src/main.rs`. Both build the debug binary with `cargo build --package ai-intervention-agent --quiet` unless `--binary` or `AIIA_CANDIDATE_BIN` names one. Neither needs Python or Node. `mcp-verify --slow` adds scenarios that take many seconds, so run it on `main` only.
5. `ui` runs `cargo xtask build-ui`, then `cargo xtask size-gate`, then `cargo xtask lottie-scan`. The commands are defined in `xtask/src/main.rs` and `xtask/src/ui.rs`. The job needs the `wasm32-unknown-unknown` target (`rustup target add wasm32-unknown-unknown`), a `wasm-bindgen` CLI of the exact version in `Cargo.lock` (`cargo install wasm-bindgen-cli --version <locked> --locked`) and `wasm-opt` on `PATH`. The size gate fails above 430 KB of brotli bytes.
6. `tools` runs the Python checks that stay. It needs Python (one version, since Python is only a tool now; 3.12 is a guess), uv 0.11.9 and Node 24 for the red team. The commands:
   - `uv sync --frozen --all-groups`
   - `uv run ruff format --check .`, `uv run ruff check .`, `uv run ty check .`
   - `uv run python scripts/check_i18n_locale_parity.py`, `check_locales.py`, `check_i18n_html_coverage.py`, `check_i18n_js_no_cjk.py --scope all`, `check_i18n_ts_no_cjk.py`, `check_i18n_duplicate_values.py`, `check_i18n_locale_shape.py`, `check_brand_color_consistency.py --quiet`
   - `uv run python scripts/gen_pseudo_locale.py --check`, `gen_i18n_types.py --check`
   - `uv run python scripts/minify_assets.py --check`, `precompress_static.py --check`, `generate_pwa_icons.py --check`
   - `uv run python scripts/bump_version.py --check`
   - `node scripts/red_team_i18n_runtime.mjs --quiet`
   - `uv run pytest -q -o log_cli=false -n 4 --dist=loadfile`
7. `vscode` stays in `vscode.yml` unchanged.

The `tools` job cannot pass while two kept doc-guard tests read `docs/rust-rewrite/`. See Weak points in `README.md` of this folder.

The release workflow stays as it is and is deferred.

Not proposed, because nothing in the repository sets them up: `cargo deny`, a Rust coverage report and a Rust benchmark gate. They replace `dependency_audit.py`, `--with-coverage` and `perf_gate.py`. `cargo audit` was in this list, and it is set up now: `make dependency-audit` runs it after the script, `release.yml` runs it on a tag, and `rustsec-audit.yml` runs it every day (see `docs/security/dependency-audit.md`).

## How the commands were checked

The `cargo xtask` names and flags come from `xtask/src/main.rs`. The alias comes from `.cargo/config.toml`. The tools that `build-ui` needs and the 430 KB budget come from `xtask/src/ui.rs`. The three plain cargo commands come from PLAN section 3 and the worker guide. The Python commands come from `scripts/ci_gate.py` and `.pre-commit-config.yaml`. No build ran.
