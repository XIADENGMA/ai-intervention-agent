# Cutover docs 2: what was run

Worker `cutover-docs-2` rewrote the contributor and process documents for the Rust product. This page records every command that those documents write or keep, the result, and the numbers measured. The runs were made in this worktree on 2026-12-03 with the cargo target folder outside the repository.

## Commits

| Commit | Documents |
| --- | --- |
| `f6034a4b` | `.github/ISSUE_TEMPLATE/bug_report.yml`, `.github/ISSUE_TEMPLATE/feature_request.yml` |
| `b3afb2c4` | `.github/PULL_REQUEST_TEMPLATE.md` and its Chinese twin |
| `9faf5d3c` | `.github/SECURITY.md` and its Chinese twin |
| `16345e7c` | `.github/SUPPORT.md` and its Chinese twin |
| `6fc3bba7`, `8fb42eb8` | `docs/workflow.md` and its Chinese twin |
| `a58e57e7` | `docs/contributor-guide-invariant-tests.md` and its Chinese twin |
| `dfb533a1` | `docs/performance.md` and its Chinese twin |
| `84b6e35c` | `docs/security/dependency-audit.md` |
| `1e9b45f6`, `996dff9f` | `.github/CONTRIBUTING.md` and its Chinese twin |
| `d13dfcc8` | `docs/release-checklist.md` (notice only) |
| `8848ba93` | `docs/release-recovery.md` and its Chinese twin (notice only) |
| `d1db7416` | The guard test edit in `tests/test_documented_commands_and_endpoints_exist_r872.py` |

## Commands that ran

| Document | Command | Result |
| --- | --- | --- |
| workflow, CONTRIBUTING | `cargo fmt --all --check` | Exit 0. |
| workflow, CONTRIBUTING | `cargo clippy --workspace --all-targets -- -D warnings` | Exit 0 after 5 m 24 s. |
| workflow, CONTRIBUTING | `cargo test --workspace --no-fail-fast` | 3,929 passed, 0 failed. |
| workflow, CONTRIBUTING | `cargo xtask contract verify` | 278 scenarios, 278 pass. |
| workflow | `cargo xtask contract mcp-verify` | 115 scenarios, 115 pass. |
| CONTRIBUTING | `cargo xtask contract verify health` | 8 scenarios, 8 pass. |
| workflow | `cargo xtask lottie-scan` | 2 files scanned, 0 failed. |
| workflow | `cargo xtask e2e` | 15 tests, 15 pass, 125 s. |
| workflow | `cargo xtask e2e session --jobs 2` | 4 tests, 4 pass, 7 s. |
| CONTRIBUTING | `cargo test -p ai-intervention-agent --test static_routes` | 15 passed. |
| workflow | `cargo run -p ai-intervention-agent -- --version` | Printed `ai-intervention-agent 1.9.2`. |
| workflow | `ai-intervention-agent web --help` | Exit 0, lists the flags. |
| workflow | `cargo run -p ai-intervention-agent -- web --port 18901 --prompt "Smoke test"` | Cargo rebuilt dependencies and did not reach the server in 30 s. The same flags on the built debug binary answered `/api/health` with 200 and `/` with 200 `text/html`. `/api/tasks` listed no task. |
| workflow, performance | `cargo xtask size-gate` | Exit 0. Brotli total 424,968 bytes of 430,000. |
| performance | `cargo xtask size-gate --budget-kb 400` | Exit 1, prints `OVER`. This is the expected result. |
| performance | `cargo xtask size-report -n 5` | Exit 0. |
| workflow | `cargo test -p xtask the_list_of_targets` | 1 passed. |
| workflow, CONTRIBUTING | `uv run ruff check .`, `uv run ruff format --check .`, `uv run ty check .` | All three pass. |
| workflow | `uv run python scripts/check_i18n_locale_parity.py` | `OK: locale JSON parity checks passed`. |
| workflow | `uv run python scripts/check_locales.py` | Passes. |
| workflow, release pages | `uv run python scripts/bump_version.py --check` | All target files agree on 1.9.2. |
| workflow | `make release-check` recipe, `scripts/check_tag_push_safety.py` | `OK`, no unpushed `v*.*.*` tag. |
| workflow, CONTRIBUTING | `uv run pytest -q` on one kept test file | 9 passed. |
| workflow | `uv run python scripts/minify_assets.py --check`, `uv run python scripts/precompress_static.py --check` | Both pass on the committed copies. |
| performance | `uv run python scripts/precompress_static.py --clean --dir <copy>` | Ran on a copy in `/private/tmp`. An earlier run in the worktree rewrote 24 `.gz` files, because the header byte is 255 from the local Python and 19 in the commit. They were restored with `git checkout`, and `--check` passes. |
| CONTRIBUTING | `node scripts/red_team_i18n_runtime.mjs` | Passes. |
| CONTRIBUTING | `uv run python scripts/check_i18n_orphan_keys.py` | `[web] 0 orphan key(s) (339 used / 356 total)`, `[vscode] 0 orphan key(s) (244 used / 244 total)`. |
| CONTRIBUTING | `uv run python scripts/check_i18n_param_signatures.py --strict` | 0 issues in both groups. |
| bug report form | `ai-intervention-agent --version` | `ai-intervention-agent 1.9.2`. |
| dependency-audit | `uv run python scripts/dependency_audit.py --gate local`, `--gate pr`, `--gate release` | Ran from a temp tree that holds the script of the branch `rust-rewrite-cutover-ci`. Each prints `PASS: npm audit has no unaccepted findings` and the note that Rust crates are not audited. |
| dependency-audit | `npm audit --audit-level=moderate --json` | Ran in a temp tree after `npm ci --ignore-scripts`. No vulnerability. |
| dependency-audit | `npm ls glob minimatch` | Ran in the same tree. It prints `(empty)` without `node_modules`. |
| dependency-audit | `gh api /advisories/GHSA-3g3m-2fjr-6pw4` | Returned the advisory, severity medium, for `glob`. |
| workflow, CONTRIBUTING | `make -n ci`, `make help`, and `make -n` of each kept target | Read with the Makefile of the branch `rust-rewrite-cutover-ci`. The six jobs and the recipes match the pairs in the pages. The Makefile of this branch still has the Python gate. |
| performance | `curl` of the routes in the cache table | Headers match the table. `/fonts/<name>` always answers 404, so the table has no row for it. |

## Commands that did not run

| Document | Command | Reason |
| --- | --- | --- |
| CONTRIBUTING | `rustup toolchain install` | It would update the shared stable toolchain. The command is the one that CI runs. |
| CONTRIBUTING, workflow | `make install`, `make install-hooks` | They write the shared virtual environment and the shared hooks folder. Their recipes were read with `make -n`. |
| workflow, CONTRIBUTING | `make ci` as one command | It needs `wasm-bindgen` and `wasm-opt` and takes more than ten minutes. Each of its six jobs ran by hand, as the rows above show. |
| workflow, CONTRIBUTING | `make pre-commit`, `pre-commit run --all-files` | The hooks may rewrite files outside this slice. Every commit ran the hooks on its own files and they passed. |
| workflow, CONTRIBUTING | `npm run vscode:check`, `make vscode-check` | The extension is outside this slice and needs `npm install`. The page text is unchanged from the base. |
| workflow | `uv run python scripts/bump_version.py X.Y.Z`, `git tag`, `git push --follow-tags` | The version stays 1.9.2 and the brief forbids a push. |
| release pages | Every command in the body | Publishing is deferred. The notice says so. |

## Numbers measured

Every number was in `docs/performance.md` when this page was written. That page keeps its figures current and the list below does not. The commands are in the page.

- The release binary is 20,378,848 bytes. `ls -l` of the binary gives it. A toolchain whose
  `rust-objcopy` cannot start leaves the symbols in: 23,480,248 bytes.
- Startup to the first `/api/health` answer: median 21.5 ms in ten runs, from 15 ms to 82 ms.
- Resident memory three seconds after the first answer: median 15,080 KiB in ten runs. After 120 requests it was 29,840 KiB.
- Route answers: medians of 0.74 to 3.1 ms in 20 requests each.
- MCP spawn up to the end of `initialize`: median 20 ms in ten runs.
- Page size: 1,450,756 bytes raw, 536,509 gzip, 424,968 Brotli. The budget is 430,000 bytes Brotli.

## Guard tests

The edit to `tests/test_documented_commands_and_endpoints_exist_r872.py` adds `docs/rust-rewrite/` to the folders that the guard does not read. The documents of the port name environment variables of the tools on purpose. After the edit the file passes.

On this branch the 41 test files that read the documents give 1,778 passed and 35 failed. 30 of the failures pin a sentence or a path that my pages no longer have, or a table that they dropped.

| Test | Why it fails |
| --- | --- |
| `TestTheCiGateFlags`, `TestTheDefaultGateAndTheLockFile` (4) | They pin sentences about `scripts/ci_gate.py`, which the branch `rust-rewrite-cutover-ci` deletes. |
| `TestTheLazyImportExamples`, `TestTheColdStartBudgets`, `TestTheSwaggerImportHappensWhereTheTextsSayIt`, r452 task queue (6) | They pin the Python import budgets, the cold start numbers and the task counter sentence of the old performance page. |
| `TestTheDependencyAuditPage` (1) | It pins a sentence about the floors of the Python gate. |
| `TestTheContributorGuideNamesRealPaths` (4) | They pin two Python paths in the invariant test guide. |
| r1090 (9) and `test_the_wrapper_table_says_where_static_is` (2) | They pin the table of page JavaScript wrappers that CONTRIBUTING no longer has. |
| r1089 private name floor, r1088 path floor (2) | The pages name fewer Python names and paths than the floors demand (20 of 25 names, 278 of 300 paths). |
| r1080 (2) | They pin `uvx` as the first install channel of the bug report form. The form now asks about the binary. |

The five other failures are not mine. They come from `docs/rust-rewrite/api/gap-page-c.md` (reply box wording), `docs/rust-rewrite/api/misc.md` (r804), `web_ui.html` (it names the page script folder, r1089), nine stale external names (r1089) and the briefs (`test_config_docs_inline_parity.py`).

In a throwaway merge of the branches `rust-rewrite-cutover-ci`, `rust-rewrite-cutover-docs-1` and this one, 63 tests of the same 41 files fail. The 33 beyond my 30 come from `scripts/README.md` (cutover-ci), the README and `docs/i18n.md` (they name the WebAssembly switch), `docs/rust-rewrite/api/cutover-docs-1.md` (a table with unescaped pipes) and other documents of cutover-docs-1.

## Statements that stay on purpose

The scan `tools/cutover/run.py docs` still lists lines of my pages. All of them are true for the Rust product.

- The invariant test guide, `workflow` and `CONTRIBUTING` say that `contract record` and the recorders need the Python oracle. That holds until the oracle is removed, and the text says what then happens.
- They name `pytest` for the tests of the Python files that stay (the stylesheets, the scripts, the locale files).
- `docs/performance.md` names `app.js`. It is the file that `build-ui` generates in `crates/ai-intervention-agent/assets/wasm/`, not the old page script. The rule `app.js is removed` of `docs-rules.tsv` matches the name only.
- The `make ci` lines name the jobs of `test.yml`, which is what the scan asks for.
- The release pages keep their bodies behind a notice.
