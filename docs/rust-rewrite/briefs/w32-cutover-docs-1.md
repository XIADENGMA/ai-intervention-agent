# Brief CUT-DOCS-1: the user-facing documents of the Rust product

Slice name: `cutover-docs-1`. Branch: `rust-rewrite-cutover-docs-1`.

The product is Rust now. The documents still say that it is a Python package: they tell the reader to run `uvx`, `pip install`, to find it on PyPI, to choose a WSGI server, and they describe a Flask process. Each of those statements is false for the branch. This job rewrites the user-facing documents so that every statement is true for the Rust product. Another job (`cutover-docs-2`) owns the contributor and process documents. A third (`cutover-ci`) owns the scripts, workflows and the Makefile. A later job removes the Python product. Do not touch what they own.

## Input

Read `docs/rust-rewrite/worker-guide.md`, `docs/rust-rewrite/cutover/README.md`, then `docs/rust-rewrite/cutover/docs.md` in full. `docs.md` lists, document by document and line by line, every statement that the cutover makes false, with the rule that matched it and what to write instead. `docs/rust-rewrite/cutover/docs-rules.tsv` holds the rules. `docs/rust-rewrite/PLAN.md` names the Rust layout and `docs/rust-rewrite/api/*.md` map each Python module to its Rust module and say what differs. The decisions in `docs/rust-rewrite/decisions.tsv` and `docs/rust-rewrite/decisions/*.tsv` say what was dropped on purpose (Waitress, Gunicorn and WSGI are dropped; live Swagger UI is not built and `/apidocs` serves a fixed page; publishing is deferred).

## What this job owns

`README.md`, `README.zh-CN.md`, `docs/README.md`, `docs/README.zh-CN.md`, `docs/architecture.md`, `docs/architecture.zh-CN.md`, `docs/configuration.md`, `docs/configuration.zh-CN.md`, `docs/deployment.md`, `docs/deployment.zh-CN.md`, `docs/i18n.md`, `docs/mcp_tools.md`, `docs/mcp_tools.zh-CN.md`, `docs/troubleshooting.md`, `docs/troubleshooting.zh-CN.md`, `docs/noise-levels.md`, `docs/noise-levels.zh-CN.md`, `docs/observability/README.md`, `docs/observability/README.zh-CN.md`. Documents that `docs.md` says have no false statement (`docs/product*.md`, `packages/vscode/README*.md`) stay as they are, unless you find a false statement the scan missed.

## How to work

1. Take one document at a time, English and Chinese twin together. For each statement of `docs.md`, read the Rust code or run the binary to learn what is true, then rewrite the text. Do not copy the advice column blindly: it says what to aim for, and the truth comes from the code. Build the binary (`cargo build -p ai-intervention-agent`) and read `--help` of each subcommand. For configuration rules read `crates/ai-intervention-agent/src/config/paths.rs` and the config tests, for the routes read `contract/routes.json`, for the MCP tool read `docs/mcp_tools.md` against the server answer (`cargo xtask contract mcp-verify` shows the recorded answers).
2. A line that `docs.md` did not list may be false too. After each document, read it once from top to bottom. Search for `Flask`, `Python`, `pip`, `uv`, `uvx`, `PyPI`, `pytest`, `gunicorn`, `waitress`, `WSGI`, `ci_gate`, `pyproject` and for paths under `src/ai_intervention_agent/` that no longer hold code (the folders `static`, `icons`, `sounds` and `templates` keep their path; the `.py` files and `static/js/*.js` go).
3. Install and run instructions. There is no PyPI package and no published release yet. Say how to get the binary from this repository: `cargo build --release -p ai-intervention-agent` (the page needs `cargo xtask build-ui` first; say what it needs: the `wasm32-unknown-unknown` target, `wasm-bindgen-cli` of the locked version and `wasm-opt`) and `cargo install --path crates/ai-intervention-agent`. Check each command by running it as far as the machine allows. The MCP client examples set `command` to the binary path and have no `args` entry, if that is how the binary starts the stdio server; check.
4. Facts that need a number (sizes, timings, memory): measure them on this machine with the command you write next to the number, or leave the number out. Do not carry a Python number over.
5. Chinese twins say the same as the English document. Keep each Chinese document in the style it has now. Keep the structure of a document (headings, tables) unless it describes something that no longer exists.
6. Do not describe a feature that the Rust product does not have, and do not hide a difference. The decisions list says what differs (for example the fields `python_version`, `python_executable` and `python_implementation`: the server keeps them and reports `n/a`, its own path and `Rust`). Where a document promised a Python behavior that the port does not keep, say what the Rust product does.

## What this job does not touch

`src/**`, `tests/**`, `crates/**`, `contract/**`, `scripts/**`, `.github/**`, `Makefile`, `pyproject.toml`, `uv.lock`, `CHANGELOG.md`, `docs/rust-rewrite/**` (except your decision log and `docs/rust-rewrite/api/cutover-docs-1.md`), and the documents of `cutover-docs-2`.

## Prove it

- Every command in a document runs, or the document says why it cannot (needs a network, needs a device). Run the commands that you write or keep. Record in `docs/rust-rewrite/api/cutover-docs-1.md` a table of document, command and result.
- Every path and link that you write resolves: check with `rg` and `ls`. Every endpoint that you name is in `contract/routes.json`. Every configuration key that you name is in `config.toml.default` or in `crates/ai-intervention-agent/src/config/`.
- After the last edit, run `python3 tools/cutover/run.py docs` on the branch. It rebuilds `docs.md` from the current files. Your documents must have no statement left, except those you can defend (for example a sentence that names Python on purpose, such as the tools that stay). List each such sentence in the report.
- The doc guard tests of the repository read these documents. Run the ones that read your files and read the failures: `uv run pytest -q tests/test_docs_name_what_the_repo_has_r1076.py tests/test_documented_commands_and_endpoints_exist_r872.py tests/test_references_into_the_code_resolve_r1088.py tests/test_links_into_the_repo_resolve_r1091.py` and `rg -l "docs/" tests | head -50` for others. Some of them fail today because they scan `docs/rust-rewrite/`; the job `cutover-docs-2` fixes that. A failure in a document that you own is yours. A failure caused by a path that exists only until the Python product goes (a `.py` file that your text no longer names) is not.

## Rules

The prose rules of the guide apply to every English sentence you write: short declarative sentences, no em dashes, sentence-case headings, no filler, no praise, no hedging. Never `git commit --no-verify`. Never push. Do not bump the version. Log each choice with `AIIA_SLICE=cutover-docs-1 tools/decide.sh`. Commit in small verified steps (one document pair per commit), at least once an hour. Stop within 150 minutes: commit, then write the report, even if a document is open, and list each open document with the reason.

## Report

Goal, the documents rewritten (twin pairs), the facts you measured with their commands, differences you found between a document and the product that are not documentation matters (list them as findings for the lead), the sentences you kept on purpose, the checks you ran with their results, the branch and the last commit. Under 60 lines.
