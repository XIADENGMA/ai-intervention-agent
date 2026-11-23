# Workflow

Development and release steps for this repo. Reusable notes live here because `TODO.md` may stay local.

## Web UI smoke test

- `uv run python scripts/manual_test.py --port 8080 --verbose --thread-timeout 0`
- Open (local): `http://127.0.0.1:8080` (LAN, once `network_security.bind_interface` is `"0.0.0.0"`: `http://ai.local:8080` or `http://<LAN-IP>:8080`, and you sign in with `network_security.api_token`)
- VS Code extension (optional): set `ai-intervention-agent.serverUrl` to an address of this computer (e.g. `http://localhost:8080`)

## Pre-commit (local CI gate)

- One command: `uv run python scripts/ci_gate.py`
  - Default local mode runs `uv sync` (it may update `uv.lock`; the shortcuts below never do), `ruff format`, ruff, ty, the i18n and locale checks, the brand-color check, the API docs checks (`docs/api/` and `docs/api.zh-CN/`), the version check, minify, precompress, pytest, and the i18n red-team smoke test. `scripts/ci_gate.py` has the exact order.
  - CI mode (check only): `uv run python scripts/ci_gate.py --ci` (add `--with-coverage` to measure coverage; the CI workflow does that on one Python version only)
  - Include VS Code: `uv run python scripts/ci_gate.py --with-vscode`
  - Shortcuts (they never rewrite `uv.lock`; after a dependency change, run `make lock` first):
    - `make ci` ≡ `uv run --frozen python scripts/ci_gate.py`
    - `make coverage` ≡ `uv run --frozen python scripts/ci_gate.py --with-coverage`
    - `make vscode-check` ≡ `uv run --frozen python scripts/ci_gate.py --with-vscode`
    - `make help` lists every shortcut
- Single tools when you fix one thing:
  - `uv run ruff check .` (`--fix` to apply)
  - `uv run ruff format .` (`--check` to verify)
  - `uv run ty check .`
  - `uv run pytest -q`
  - `uv run python scripts/minify_assets.py`
  - `uv run python scripts/precompress_static.py`
  - `uv run python scripts/check_i18n_locale_parity.py`; `uv run python scripts/check_locales.py` covers VS Code manifest strings (`package.nls*.json`) and shared `aiia.*` keys (`ci_gate.py` runs both)
  - `uv run python scripts/bump_version.py --check --from-pyproject`
- VS Code: `npm run vscode:check` (headless Linux: `xvfb-run -a npm run vscode:check`; fnm: `fnm exec --using v24.14.0 -- npm run vscode:check`)
  - Creates a `.vsix` under `packages/vscode/` (gitignored). `ci_gate.py --with-vscode` removes it before and after. After a manual run: `rm -f packages/vscode/*.vsix`

## Release (tag triggers `.github/workflows/release.yml`)

- Run `export UV_FROZEN=1` first and keep it set for the whole release: with it, `uv` never rewrites `uv.lock` (a uv config that makes a PyPI mirror the default index does that otherwise). [`release-checklist.md`](release-checklist.md) has the steps in order.
- Sync versions (no `v` prefix on the argument): `uv run python scripts/bump_version.py X.Y.Z`
  - Touches `pyproject.toml`, `uv.lock`, `package.json`, `package-lock.json`, `packages/vscode/package.json`, `.github/ISSUE_TEMPLATE/bug_report.yml`, `CITATION.cff`
  - Sets `CITATION.cff` `version` and `date-released` from `## [X.Y.Z] - YYYY-MM-DD` in `CHANGELOG.md` (promote `[Unreleased]` first; without that heading the script leaves the date and warns)
  - Optional: `--ci-gate --with-vscode`
- `git commit -m "<type>: <message>"`
- `git tag -a vX.Y.Z -m "vX.Y.Z"`
- `make release-check` before push (counts local tags vs `origin`; fails at four or more unpushed `v*.*.*` tags)
- `git push --follow-tags origin main` (or push tags one by one if the check failed)
- If the release pipeline fails: fix, bump patch, tag again. Do not retag a version already on PyPI or Open VSX. See [`release-recovery.md`](release-recovery.md).

## Post-release checks

- GitHub Actions: `Tests`, `VSCode Extension (Lint/Test)`, and `Release` are green ([actions](https://github.com/XIADENGMA/ai-intervention-agent/actions); `gh run list --limit 20`, `gh run watch <run-id> --exit-status`)
- PyPI: latest `ai-intervention-agent` is `X.Y.Z` ([pypi](https://pypi.org/project/ai-intervention-agent/))
- Open VSX: `xiadengma.ai-intervention-agent` is `X.Y.Z` ([open-vsx](https://open-vsx.org/extension/xiadengma/ai-intervention-agent))
- GitHub Releases: assets include `.whl`, `.tar.gz`, `.vsix` (`gh release view vX.Y.Z`)
