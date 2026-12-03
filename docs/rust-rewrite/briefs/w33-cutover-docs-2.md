# Brief CUT-DOCS-2: the contributor and process documents of the Rust product

Slice name: `cutover-docs-2`. Branch: `rust-rewrite-cutover-docs-2`.

The product is Rust now. The contributor documents still tell a contributor to run `uv sync`, `pytest`, `make ci` against a Python package, to read Python docstrings, to bump a PyPI release. Each of those statements is false for the branch. This job rewrites the contributor and process documents so that every statement is true for the Rust product and the tools that stay. Another job (`cutover-docs-1`) owns the user-facing documents. A third (`cutover-ci`) owns the scripts, workflows, hooks and the Makefile, and writes `scripts/README.md`. A later job removes the Python product. Do not touch what they own.

## Input

Read `docs/rust-rewrite/worker-guide.md`, `docs/rust-rewrite/cutover/README.md`, `docs/rust-rewrite/cutover/docs.md` in full, `docs/rust-rewrite/cutover/ci.md` (what the new CI, hooks and Makefile do; the CI job is written in parallel, so read its brief `docs/rust-rewrite/briefs/w31-cutover-ci.md` as the plan and `git log rust-rewrite-cutover-ci` when it has commits) and `docs/rust-rewrite/cutover/tests.tsv` (which test files stay and run with pytest). `docs.md` lists, line by line, every statement that the cutover makes false, with the rule and what to write instead. `docs/rust-rewrite/cutover/docs-rules.tsv` holds the rules.

## What this job owns

`docs/performance.md`, `docs/performance.zh-CN.md`, `docs/workflow.md`, `docs/workflow.zh-CN.md`, `docs/contributor-guide-invariant-tests.md`, `docs/contributor-guide-invariant-tests.zh-CN.md`, `docs/security/dependency-audit.md`, `.github/CONTRIBUTING.md`, `.github/CONTRIBUTING.zh-CN.md`, `.github/ISSUE_TEMPLATE/bug_report.yml`, `.github/ISSUE_TEMPLATE/feature_request.yml`, `.github/PULL_REQUEST_TEMPLATE.md`, `.github/PULL_REQUEST_TEMPLATE.zh-CN.md`, `.github/SECURITY.md`, `.github/SECURITY.zh-CN.md`, `.github/SUPPORT.md`, `.github/SUPPORT.zh-CN.md`, `docs/release-checklist.md`, `docs/release-recovery.md`, `docs/release-recovery.zh-CN.md`. The last three describe the Python release. Publishing is deferred. Put a short notice at the top of each that says so and keep the body, so that the history of the old release flow stays readable; do not rewrite them.

Two kept doc guard tests read `docs/**/*.md`, so they read `docs/rust-rewrite/**`: `tests/test_documented_commands_and_endpoints_exist_r872.py` and `tests/test_references_into_the_code_resolve_r1088.py`. You own the edit that makes them skip `docs/rust-rewrite/`. Read `docs/rust-rewrite/cutover/README.md` (Weak points) for the numbers. Make the smallest change and run both tests.

## How to work

1. Take one document at a time, English and Chinese twin together. For each statement of `docs.md`, find what is true now (read the Rust code, the new CI plan, the new Makefile once `cutover-ci` has commits, the test table) and rewrite the text. The advice column says what to aim for; the truth comes from the repository.
2. `docs/performance*.md` has the most statements (39 and 37). Read the Python numbers, throw away what describes Python internals, and write what a Rust contributor needs: how to measure the startup time, the memory of the idle server, the answer time of a few routes, the size of the WASM page (the gate is 430,000 bytes of Brotli, `cargo xtask size-gate`), and where the numbers come from. Measure each number on this machine and write the command next to it, or leave the number out. The Python benchmark tools are removed; say that no Rust benchmark gate exists.
3. `docs/contributor-guide-invariant-tests.*` describes how invariant tests are written with pytest. Some stay (the kept test files), some go (the Python backend tests). Say which tests exist now: `cargo test --workspace`, the contract replay (`cargo xtask contract verify`, `mcp-verify`), the browser scripts under `tools/browser/`, the e2e rig (`cargo xtask e2e`), and the pytest files that stay (`tests.tsv`, fates `keep` and `rewrite`). Say how to add a test of each kind.
4. `docs/workflow.*`: the day-to-day flow of a contributor, with the real commands.
5. `.github/*`: the bug report asks for `uvx`, a PyPI version and a Python version; ask for the binary version (`ai-intervention-agent --version`), the operating system and how the server was started. Keep the structure of each template.
6. After each document, read it once from top to bottom. A line that `docs.md` did not list may be false too. Search for `Flask`, `Python`, `pip`, `uv`, `uvx`, `PyPI`, `pytest`, `ci_gate`, `pyproject` and for paths that go away (`.py` files of the product, `static/js/*.js` except the files that stay: see `docs/rust-rewrite/cutover/files.tsv`).

## What this job does not touch

`src/**`, `crates/**`, `contract/**`, `scripts/**`, `Makefile`, `.pre-commit-config.yaml`, `.github/workflows/**`, `.github/dependabot.yml`, `pyproject.toml`, `uv.lock`, `CHANGELOG.md`, `docs/rust-rewrite/**` (except your decision log and `docs/rust-rewrite/api/cutover-docs-2.md`), `tests/**` except the two guard tests above, and the documents of `cutover-docs-1`.

## Prove it

- Every command in a document runs, or the document says why it cannot. Run the commands that you write or keep. Record in `docs/rust-rewrite/api/cutover-docs-2.md` a table of document, command and result.
- Every path and link that you write resolves (`rg`, `ls`).
- After the last edit, run `python3 tools/cutover/run.py docs` on the branch. Your documents must have no statement left, except those you can defend. List each in the report.
- Run the doc guard tests that read your files and read the failures: `uv run pytest -q tests/test_docs_name_what_the_repo_has_r1076.py tests/test_documented_commands_and_endpoints_exist_r872.py tests/test_references_into_the_code_resolve_r1088.py tests/test_links_into_the_repo_resolve_r1091.py`, and find the others with `rg -l "docs/|CONTRIBUTING|\\.github" tests | head -60`. A failure caused by a path that exists only until the Python product goes is not yours; say so.

## Rules

The prose rules of the guide apply to every English sentence you write: short declarative sentences, no em dashes, sentence-case headings, no filler, no praise, no hedging. Keep each Chinese document in the style it has now. Never `git commit --no-verify`. Never push. Do not bump the version. Log each choice with `AIIA_SLICE=cutover-docs-2 tools/decide.sh`. Commit in small verified steps (one document pair per commit), at least once an hour. Stop within 150 minutes: commit, then write the report, even if a document is open, and list each open document with the reason.

## Report

Goal, the documents rewritten (twin pairs), the numbers you measured with their commands, the guard-test edit and its result, differences between a document and the product that are not documentation matters (findings for the lead), the sentences you kept on purpose, the checks you ran with their results, the branch and the last commit. Under 60 lines.
