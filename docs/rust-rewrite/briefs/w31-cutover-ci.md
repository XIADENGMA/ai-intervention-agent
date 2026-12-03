# Brief CUT-CI: CI, hooks, Makefile and scripts for the Rust product

Slice name: `cutover-ci`. Branch: `rust-rewrite-cutover-ci`.

The cutover is the last step of the rewrite. The product is Rust now. This job changes the build and check tooling of the repository so that it fits a Rust product with a small Python tools stack. Two other jobs run beside it: `cutover-docs-1` and `cutover-docs-2` rewrite the documents, and a later job (`cutover-src`) removes the Python product and the hand-written page JavaScript. This job removes no product file and edits no test of the product. The Python product still runs in this branch, because browser parity jobs use it as the oracle. Do not touch it.

## Input

Read `docs/rust-rewrite/cutover/README.md`, then `docs/rust-rewrite/cutover/ci.md` in full. `ci.md` lists every workflow, every pre-commit hook, every stage of `scripts/ci_gate.py` and every Makefile target with its fate and a replacement. `docs/rust-rewrite/cutover/files.tsv` holds the rows of `.github/**`, `scripts/**`, `Makefile`, `.pre-commit-config.yaml` and `.github/dependabot.yml`. `docs/rust-rewrite/cutover/tests.tsv` and `judgments.tsv` hold the fate of each test file. Where `ci.md` says "a guess", check it and write what you found in the decision log.

## What this job owns

1. `.github/workflows/test.yml`: rewrite it as `ci.md` proposes (jobs `fmt`, `clippy`, `test`, `contract`, `ui`, `tools`). Keep the triggers, the concurrency group, the permissions, the `paths-ignore` rule and the Chinese comment style of the file. Pin every action by commit hash with the version in a comment, as the file does today. To find the hash of a new action, use `gh api repos/<owner>/<repo>/git/ref/tags/<tag>` (and dereference an annotated tag) or `git ls-remote https://github.com/<owner>/<repo> refs/tags/<tag>`. Never write a hash that you did not read from the remote.
2. `.github/workflows/codeql.yml`: analyse `rust` and `javascript-typescript`. If the pinned CodeQL action does not support `rust`, bump the pin to a version that does and say so in the decision log.
3. `.github/workflows/latest-deps.yml`: remove (`git rm`). `.github/dependabot.yml`: add the `cargo` ecosystem with the same schedule and grouping style as the others. Leave `release.yml` as it is (deferred) and leave `vscode.yml`, `actionlint.yml`, `dependency-review.yml`, `scorecard.yml` and `bump_version.yml` as they are, except that `bump_version.yml` must still work with the new `bump_version.py`.
4. `.pre-commit-config.yaml`: remove the two generated-docs hooks, add `cargo fmt --all --check` (commit stage, files `\.rs$`) and `cargo clippy --workspace --all-targets -- -D warnings` (pre-push stage), as `ci.md` proposes. Do not change the `uv run` hooks yet: `pyproject.toml` and `uv.lock` change in a later job, after the oracle goes. The `ty-check` hook stays as it is for now.
5. `Makefile`: the targets as in the table of `ci.md` (`lint`, `test`, `ci`, `vscode-check`, `clean` change; `coverage`, `docs`, `docs-check` go; `dependency-audit` is deferred). `make ci` must run the same jobs as the new `test.yml`, so that a contributor can run what CI runs.
6. `scripts/`: act on every row of `files.tsv` that names a file under `scripts/`.
   - `remove` rows: `git rm` the script together with the tests that exist only for it. Use `tests.tsv` and `judgments.tsv` (class `scripts` and `packaging-ci-docs`, fate `drop-with-python`) and `rg` for the script name in `tests/`. A test file that also checks something that stays (the file has other subjects) is not removed whole: say so in the decision log and leave it for the later test job, or edit it when the edit is small and obvious.
   - `rewrite` rows: `dependency_audit.py` (drop the pip half, keep the npm half, add `cargo audit` only if `cargo audit` is installed here, otherwise leave a clear note), `bump_version.py` (add `Cargo.toml` `workspace.package.version` and check that every `crates/*/Cargo.toml` takes the workspace version; keep `pyproject.toml`, `uv.lock`, `package.json`, `package-lock.json` and `CITATION.cff` while they exist), `check_i18n_orphan_keys.py` and `check_i18n_param_signatures.py` (scan `crates/aiia-ui*/src` and the server crate for key uses instead of `static/js/*.js` and `templates/`; the locale keys live in `src/ai_intervention_agent/static/locales/*.json`), `red_team_i18n_runtime.mjs` (the extension `i18n.js` only), `scripts/README.md` (list what is there after your changes).
   - The CJK scan: `check_i18n_js_no_cjk.py` scans page JavaScript that goes away. Add `scripts/check_i18n_rs_no_cjk.py` (or extend the existing one with a scope) that scans `crates/aiia-ui*/src` for CJK text outside tests and comments, and wire it into the `tools` job and the `ci` target. State in the decision log what it allows.
   - `keep` rows: leave them.
   - Where a rewritten script has tests in `tests/`, update the test with it (class `scripts`, fate `rewrite`), so that the test still passes. Run it.
7. `tools/ui-dev/README.md` and any README in a file you own: make them true.

## What this job does not touch

`src/**`, `tests/**` except the tests of the scripts you change or remove, `pyproject.toml`, `uv.lock`, `MANIFEST.in`, `pytest.ini`, `crates/**`, `contract/**`, `tools/golden/**`, `tools/browser/**`, `packages/vscode/**`, `docs/**` (the docs jobs own them), `CHANGELOG.md`.

## Prove it

CI cannot run here, so prove each job by running its commands locally, in the order of the workflow:

- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace --no-fail-fast` (this is long and the machine is loaded: run it once at the end with `timeout 2400`, and run narrower targets while you work), `cargo xtask contract verify`, `cargo xtask contract mcp-verify`, `cargo xtask build-ui`, `cargo xtask size-gate`, `cargo xtask lottie-scan`.
- For the `tools` job, run every command that it lists, with `uv run`. A command that fails because of a file this job does not own is a finding: log it, do not fix it outside your files.
- Parse every workflow with `python -c "import yaml,sys; yaml.safe_load(open(sys.argv[1]))"`, check that each `uses:` line is a 40-character hash with a version comment (`rg "uses: .*@[0-9a-f]{40} # v"`), and read each `run:` step once for a path or a flag that does not exist (`rg` the names against the repository). `actionlint` is not installed: do not install it. If `docker` is available and the image `rhysd/actionlint` is already local, run it; otherwise say that you could not.
- `uv run pre-commit run --all-files` before the last commit. A hook that fails on a file you do not own is a finding.
- `make -n ci` and `make -n lint` print the commands without running them: read them.

## Rules

Read `docs/rust-rewrite/worker-guide.md` first. The rule about the Python baseline does not change for this job: do not edit `src/ai_intervention_agent/*.py`. Workflow comments, Makefile comments and script docstrings follow the style of the file you edit (Chinese in the workflows and the Makefile, as today). Prose in `scripts/README.md` and in your report follows the prose rules of the guide. Never `git commit --no-verify`. Never push. Do not bump the version. Log each choice with `AIIA_SLICE=cutover-ci tools/decide.sh`. Commit in small verified steps, at least once an hour. Stop within 150 minutes: commit, then write the report, even if an item is open, and list each open item with the file and the reason.

## Report

Goal, what changed (by file), the list of jobs of the new `test.yml` with the local command result of each, the scripts removed, rewritten and added with their tests, the findings about files you do not own, the checks you ran, the branch and the last commit. Under 60 lines.
