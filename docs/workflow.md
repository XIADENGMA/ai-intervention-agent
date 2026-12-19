# Workflow

Development and release steps for this repo. Reusable notes live here because `TODO.md` may stay local.

## Web UI smoke test

- `cargo run -p ai-intervention-agent -- web --port 8080 --prompt "Smoke test" --predefined-options "Yes|||No"`
  - A built binary takes the same flags: `ai-intervention-agent web --port 8080 --prompt "Smoke test"`. `ai-intervention-agent web --help` lists all of them.
- Open (local): `http://127.0.0.1:8080` (LAN, once `network_security.bind_interface` is `"0.0.0.0"`: `http://ai.local:8080` or `http://<LAN-IP>:8080`, and you sign in with `network_security.api_token`)
- The page is WebAssembly. After a change under `crates/aiia-ui*`, run `cargo xtask build-ui`, then build the server again: the binary embeds the files that `build-ui` writes. `build-ui` needs `wasm-bindgen` (the CLI of the version that `Cargo.lock` locks) and `wasm-opt` on `PATH`, and it says which one is missing.
- VS Code extension (optional): set `ai-intervention-agent.serverUrl` to an address of this computer (e.g. `http://localhost:8080`)

## Before you commit (local CI)

- One command: `make ci` runs the jobs of the CI workflow. `make help` lists every shortcut.
- Rust, one check at a time:
  - `cargo fmt --all` (`--check` to verify)
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo clippy --workspace --exclude ai-intervention-agent --exclude aiia-contract --exclude xtask --target wasm32-unknown-unknown --lib -- -D warnings` for the page crates, whose code the host build does not read
  - `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --document-private-items`, and the same command with `--exclude ai-intervention-agent --exclude aiia-contract --exclude xtask --target wasm32-unknown-unknown` added, for the page crates
  - `cargo test --workspace`
- Contract replay (the recorded HTTP and MCP behavior; see [`contributor-guide-invariant-tests.md`](contributor-guide-invariant-tests.md)):
  - `cargo xtask contract verify` builds the binary, replays every scenario in `contract/scenarios/` and compares the answers with `contract/golden/`
  - `cargo xtask contract mcp-verify` does the same for the MCP scenarios in `contract/mcp/` (`--slow` adds the scenarios that take many seconds)
  - `contract record` and `contract mcp-record` need the Python oracle to write new golden files. They cannot run after the Python product is removed. The recorded files stay as the contract.
- Page, after a change under `crates/aiia-ui*`:
  - `cargo xtask build-ui` writes the page files, and `cargo xtask size-gate` fails when their Brotli size is above 430,000 bytes
  - `cargo xtask lottie-scan` fails on a Lottie file that the page player does not draw
  - `cargo xtask e2e` builds the binary and runs the end-to-end tests (`e2e_session`, `e2e_state`, `e2e_stories`)
  - On macOS, if a rebuild prints `rust-objcopy` / `libLLVM.dylib` warnings, export `DYLD_FALLBACK_LIBRARY_PATH` as in [troubleshooting §26](troubleshooting.md#26-cargo-xtask-build-ui-stops-with-the-wasm32-target-is-not-installed) before `cargo xtask e2e`, `cargo xtask contract …`, or `cargo build -p ai-intervention-agent`.
- Python tools that stay (checks, generators and the tests of kept files). The `make` shortcuts never rewrite `uv.lock`, because the Makefile sets `UV_FROZEN`. Plain `uv sync` and `uv run` may update it. After a dependency change, run `make lock` first.
  - `make install` ≡ `uv sync --frozen --all-groups`
  - `uv run ruff check .` (`--fix` to apply)
  - `uv run ruff format .` (`--check` to verify)
  - `uv run ty check .`
  - `uv run pytest -q`
  - `uv run python scripts/minify_assets.py` and `uv run python scripts/precompress_static.py` write the `.min.*`, `.br` and `.gz` copies beside the files under `src/ai_intervention_agent/static/`. Run both after you edit a CSS or JS file there. The pre-commit hooks check that the copies are fresh.
  - `uv run python scripts/check_i18n_locale_parity.py`; `uv run python scripts/check_locales.py` covers VS Code manifest strings (`package.nls*.json`) and shared `aiia.*` keys
  - `uv run python scripts/bump_version.py --check`
  - `make dependency-audit` ≡ `uv run --frozen python scripts/dependency_audit.py --gate local`, then `cargo audit --no-yanked`, then `uv run --frozen python scripts/yanked_crates.py`: the first audits the npm lockfile (see [`security/dependency-audit.md`](security/dependency-audit.md)), the second `Cargo.lock` for vulnerabilities (`cargo install cargo-audit --locked` installs it; `.cargo/audit.toml` lists the notices that were read and accepted), and the third fails when a locked crates.io version is yanked or cannot be read
- VS Code: `npm run vscode:check` (headless Linux: `xvfb-run -a npm run vscode:check`; fnm: `fnm exec --using 24 -- npm run vscode:check`)
  - Creates a `.vsix` under `packages/vscode/` (gitignored). After a manual run: `rm -f packages/vscode/*.vsix`
- Hooks:
  - `make install-hooks` ≡ `uv run --frozen pre-commit install --hook-type pre-commit --hook-type pre-push --hook-type commit-msg`. The `commit-msg` hook removes the `Co-authored-by` lines of AI agents (Claude, Cursor, Codex, Copilot, aider and others) from the commit message and refuses a commit whose author or committer is an AI agent. The `pre-push` hook runs the same check on the commits that no remote has yet. See [Commit attribution](../.github/CONTRIBUTING.md#commit-attribution).
  - `make pre-commit` ≡ `uv run --frozen pre-commit run --all-files`

## Landing a commit on `main`

The ruleset `main protect` has no bypass, and it requires the check `tools` of the `Tests` workflow. `main` takes a commit only after `tools` has passed on that same commit, so `git push origin main` of a new commit is refused. Run the workflow on `develop` first. `test.yml` watches `develop` and `main`.

```sh
git push origin HEAD:develop    # starts Tests on this commit
gh run watch                    # wait until the job `tools` is green
git push origin HEAD:main       # the same commit, so the check is already there
```

- A pull request into `main` works too: the check runs on the pull request.
- A commit that changes only `LICENSE` or files under `.github/ISSUE_TEMPLATE/` does not start `Tests` (`paths-ignore`), so `tools` never reports and `main` refuses the commit. Put another changed file into the same commit.
- `develop` may stay where it is. Delete it with `git push origin --delete develop` if you do not want it.
- The manual workflow `Bump Version` pushes its commit to the branch it runs on, with the token of the run. On `main` the ruleset refuses that push. GitHub starts no workflow for a push made with that token, so the commit would carry no `tools` check on `develop` either. Bump on your machine, as the release checklist says.

## Release

`.github/workflows/release.yml` builds the Rust binary into one wheel for each of five platforms and publishes them when a tag is pushed. A tag push runs `Tests` again, builds and smoke-tests the five wheels, and then publishes. `gh workflow run release.yml --ref <branch>` runs everything except the publishing (see [Try the workflow without publishing](release-recovery.md#try-the-workflow-without-publishing)). [`release-checklist.md`](release-checklist.md) lists the steps in order. In short:

- Run `export UV_FROZEN=1` first and keep it set for the whole bump. With it set, `uv` never rewrites `uv.lock`. Without it, a uv config that makes a package mirror the default index rewrites the lock.
- Sync versions (no `v` prefix on the argument): `uv run python scripts/bump_version.py X.Y.Z`
  - Touches every file that holds the version. `uv run python scripts/bump_version.py --check` fails when one of them disagrees.
- `git commit -m "<type>: <message>"`
- `git tag -a vX.Y.Z -m "vX.Y.Z"`
- `make release-check` ≡ `uv run --frozen python scripts/check_tag_push_safety.py` before push (it counts local tags against `origin` and fails at four or more unpushed `v*.*.*` tags)
- `git push origin HEAD:develop`, then wait until the job `tools` is green on the release commit (see [Landing a commit on `main`](#landing-a-commit-on-main))
- `git push --follow-tags origin main` (or push tags one by one if the check failed)
- If a release step fails, see [`release-recovery.md`](release-recovery.md).
