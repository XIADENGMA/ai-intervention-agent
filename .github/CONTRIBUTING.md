# Contributing

> English | [简体中文](./CONTRIBUTING.zh-CN.md)

This page is the short checklist for day-to-day work. The full local pipeline is in
[`docs/workflow.md`](../docs/workflow.md) and [`docs/workflow.zh-CN.md`](../docs/workflow.zh-CN.md).

## Getting started

Install Rust with `rustup`. In the repository, run `rustup toolchain install`. It reads
`rust-toolchain.toml`, which asks for `clippy`, `rustfmt` and the `wasm32-unknown-unknown` target.

```bash
git clone https://github.com/xiadengma/ai-intervention-agent.git
cd ai-intervention-agent

rustup toolchain install
uv sync --frozen --all-groups    # same as: make install
make install-hooks      # pre-commit + pre-push + commit-msg hooks

fnm use 24              # VS Code extension and the i18n red-team of make ci; CI uses Node 24 (see .github/workflows/)
npm install
```

On macOS and Linux, `fnm` is the usual Node manager; on Windows, use `nvm-windows`. The Python
packages that `uv sync` installs are development tools (ruff, ty, pytest). The product is the Rust
workspace.

## Run checks before you push

```bash
make ci                                      # the CI jobs in order: fmt, clippy, test, contract, ui, tools (recommended)
make vscode-check                            # VS Code extension tests + VSIX build
make help                                    # all shortcuts

cargo fmt --all --check                      # one Rust check at a time
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo xtask contract verify                  # recorded HTTP behavior
cargo xtask contract mcp-verify              # recorded MCP behavior

node scripts/red_team_i18n_runtime.mjs       # i18n runtime only
```

Requirement: zero warnings, zero errors, all tests green. `make` targets are thin wrappers;
[`.github/workflows/test.yml`](workflows/test.yml) is the source of truth, and `make ci` runs its
jobs in the same order. `make ci` needs the tools of `cargo xtask build-ui`: `wasm-bindgen` and
`wasm-opt`. See [`scripts/README.md`](../scripts/README.md) for the scripts.

### Pre-commit

If `git commit` fails a hook (format, lint, type-check, locale parity, minified assets, brand-color
guard, and so on), fix the cause and commit again.

- Do not use `git commit --no-verify` or `SKIP=hook-id` to bypass hooks.
- Read the hook output, run the regen script it names (`scripts/minify_assets.py`,
  `scripts/precompress_static.py`, `scripts/gen_pseudo_locale.py`, …) or `cargo fmt --all`, stage,
  and retry.
- If a hook is wrong, change the hook or its config instead of bypassing it.

Run all hooks manually: `make pre-commit` or `uv run pre-commit run --all-files`.

## Commit messages

Format: `<emoji> <type>(<scope>): <subject>`

| Emoji  | Type     | Notes                                                                                                  |
| ------ | -------- | ------------------------------------------------------------------------------------------------------ |
| ✨     | feat     | New feature (non-breaking)                                                                             |
| 🐛     | fix      | Bug fix                                                                                                |
| 📝     | docs     | Documentation only                                                                                     |
| ✅ / 🧪 | test     | Tests (`🧪` new coverage; `✅` fixes or migrations)                                                    |
| 🔧     | chore    | CI, dependencies, tooling                                                                              |
| 🔒     | security | Security-related                                                                                       |
| ♻️     | refactor | Behavior-preserving refactor                                                                         |
| 💥     | breaking | Breaking change (flag in the PR title)                                                                 |
| 🔖     | release  | Version bump                                                                                           |

Examples:

```
✨ feat(mcp): expose server metadata, tool annotations, and icons
🐛 fix(notification): route Bark through MCP backend for plugin-only sessions
🧪 test(server-identity): cover icon/version fallback paths
```

### Commit attribution

AI coding tools (Claude Code, Cursor, Codex, Copilot CLI, aider and others) can add a
`Co-authored-by: <tool> <address>` line to a commit message. GitHub lists the tool in the
repository's Contributors because of that line. This project does not want AI agents there.

`make install-hooks` installs a `commit-msg` hook, [`scripts/strip_ai_coauthors.py`](../scripts/strip_ai_coauthors.py).
It removes the `Co-authored-by` lines of AI agents from the message and says which lines it removed.
It refuses a commit whose author or committer is an AI agent: set a human `user.name` and
`user.email` for that. The same script runs in the `pre-push` stage on the commits that no remote
has yet, so a commit made with `--no-verify` or through a library that skips hooks stops there.

- It matches the `Co-authored-by` line only, because only that line makes a Contributor. Other
  lines (`Made-with:`, `Assisted-by:`) stay. Automation bots (Dependabot) and people stay.
- Check the whole history: `python3 scripts/strip_ai_coauthors.py --scan --all` (exit 1 when a commit has one).
- Fix unpushed commits: `git rebase <base> --exec 'python3 scripts/strip_ai_coauthors.py --amend-head'`.
- The hook runs on your machine only. A push made with `--no-verify` and a commit made on github.com
  (for example a suggestion from a review bot, or **Squash and merge**) do not pass it. The `tools` job
  of CI runs `scripts/strip_ai_coauthors.py --scan HEAD` over the whole history of every push and pull
  request, and turns red when it finds such a line or identity. `make ci` runs the same line.

## Documentation

| Topic | Path |
| --- | --- |
| Architecture, MCP tools, config | [`docs/`](../docs/README.md) |
| Full dev and release pipeline | [`docs/workflow.md`](../docs/workflow.md) |
| How to measure speed and size | [`docs/performance.md`](../docs/performance.md) |
| i18n keys and locales | [`docs/i18n.md`](../docs/i18n.md) |
| Script entrypoints | [`scripts/README.md`](../scripts/README.md) |
| VS Code extension | [`packages/vscode/README.md`](../packages/vscode/README.md) |

## Tests

```bash
make test                    # cargo test --workspace, then pytest
cargo test -p ai-intervention-agent --test static_routes
cargo xtask contract verify  # one scenario: cargo xtask contract verify health
uv run pytest -q tests/test_your_feature.py
make ci                      # the CI jobs before you push
```

New behavior should get a test where it lives. A Rust crate keeps its tests in `#[cfg(test)]`
modules and in `crates/<crate>/tests/`. HTTP and MCP behavior has a recorded scenario under
`contract/`. A pytest file under `tests/` checks the files that stay outside Rust: the stylesheets,
the page template, the locale files, the Markdown pages, the scripts and the VS Code extension.
Invariant and doc-vs-code checks are described in
[`docs/contributor-guide-invariant-tests.md`](../docs/contributor-guide-invariant-tests.md).

## Translations

User-visible strings live in:

- Web UI: `src/ai_intervention_agent/static/locales/`
- VS Code: `packages/vscode/locales/`, `packages/vscode/l10n/`, `package.nls*.json`

Keep `en`, `zh-CN`, `zh-TW`, and `_pseudo` in sync. See [`docs/i18n.md`](../docs/i18n.md). After
locale edits, run `node scripts/red_team_i18n_runtime.mjs`.

### Translation keys in code

Every key that code uses must exist in every locale file, and the `{{name}}` placeholders of a key
must match its call sites. The scripts read the source text, so a key has to be a string literal in
the call.

In the page (Rust), the key is the first argument of a call to `t`. A call through the translate
seam passes the placeholder values as an optional second argument. A call from the image rules
passes them as name and value pairs:

```rust
seams.translate.t("status.loadFailed", None);
words.t("status.sizeLabelKB", &[("name", name), ("size", &number)]);
```

`I18n` in `crates/aiia-ui/src/i18n.rs` implements the translate seam of
`crates/aiia-ui/src/seams.rs`.

In the extension (JavaScript and TypeScript), the helpers `t`, `_t`, `tl`, `hostT` and `__ncT` in
`packages/vscode/` call `AIIA_I18N.t` of `packages/vscode/i18n.js`.

The checks:

- `scripts/check_i18n_orphan_keys.py` lists locale keys that no code uses. It warns and exits 0.
- `scripts/check_i18n_param_signatures.py --strict` fails when a call passes other placeholder
  names than the key holds.
- `tests/test_i18n_used_keys_exist.py` fails when code uses a key that a locale file lacks.

A new helper that wraps `t` has to be known to these scripts and tests. Add its name to their
call-site patterns, or its call sites go unchecked.

## Pull requests

1. Branch from `main`: `git checkout -b feat/<short-name>`
2. Run `make ci` until green, push to your fork, open a PR
3. Use [`PULL_REQUEST_TEMPLATE.md`](PULL_REQUEST_TEMPLATE.md)
4. Self-review the main paths you changed
5. Wait for the GitHub Actions checks that start on your PR. `OSSF Scorecard` runs on `main`, not on PRs.
   - `Dependency Review`: every PR
   - `Tests`: every PR, unless it changes only issue templates or `LICENSE`
   - `CodeQL`: every PR, unless it changes only Markdown, `docs/`, locale files, `.github/` or `LICENSE`
   - `VSCode Extension (Lint/Test)`: when you change `packages/vscode/`, the two VS Code scripts in `scripts/`, `package.json` or `package-lock.json`
   - `Workflow Lint`: when you change `.github/workflows/`
   - `RustSec Audit`: when you change `Cargo.lock`, `.cargo/audit.toml` or `.github/workflows/rustsec-audit.yml`
6. Maintainer review; squash or `--no-ff` merge when approved

## Security issues

Do not open a public issue. Follow [`.github/SECURITY.md`](SECURITY.md).

## Getting help

- Bug → [bug_report.yml](https://github.com/xiadengma/ai-intervention-agent/issues/new?template=bug_report.yml)
- Feature → [feature_request.yml](https://github.com/xiadengma/ai-intervention-agent/issues/new?template=feature_request.yml)
- Questions → [Discussions](https://github.com/xiadengma/ai-intervention-agent/discussions)

## Code of conduct

By participating you agree to [`.github/CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md).
