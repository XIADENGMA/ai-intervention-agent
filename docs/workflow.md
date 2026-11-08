## WorkFlow

This document describes the recommended development and release workflow for this project. Since `TODO.md` may be gitignored as a personal/local file, the reusable workflow is maintained under `docs/`.

### Web UI / real-machine verification

- `uv run python scripts/manual_test.py --port 8080 --verbose --thread-timeout 0`
- Open (local): `http://127.0.0.1:8080` (LAN, once `network_security.bind_interface` is `"0.0.0.0"`: `http://ai.local:8080` or `http://<LAN-IP>:8080`)
- VSCode extension (optional): set `ai-intervention-agent.serverUrl` to your server URL (e.g. `http://ai.local:8080`)

### Pre-commit (Local CI Gate)

- One-command gate (recommended): `uv run python scripts/ci_gate.py`
  - Default is **local mode**: auto-formats (`ruff format`) and runs ruff/ty/pytest/minify/precompress
  - CI mode (check-only; no auto-format and no static-asset rewrites): `uv run python scripts/ci_gate.py --ci --with-coverage`
  - Include VSCode checks: `uv run python scripts/ci_gate.py --with-vscode`
  - Makefile shortcuts (thin wrappers — pick whichever your muscle memory prefers):
    - `make ci` ≡ `uv run python scripts/ci_gate.py`
    - `make coverage` ≡ `uv run python scripts/ci_gate.py --with-coverage`
    - `make vscode-check` ≡ `uv run python scripts/ci_gate.py --with-vscode`
    - `make help` lists every shortcut; `make` (no args) prints the same table.
- Individual tool commands (for targeted fixing):
  - Lint: `uv run ruff check .` (auto-fix: `uv run ruff check --fix .`)
  - Format: `uv run ruff format .` (check-only: `uv run ruff format --check .`)
  - Type check: `uv run ty check .`
  - Test: `uv run pytest -q`
  - Minify: `uv run python scripts/minify_assets.py`
  - Precompress static assets: `uv run python scripts/precompress_static.py`
  - Locale parity check (keys + nested shapes + ICU placeholders): `uv run python scripts/check_i18n_locale_parity.py`; `uv run python scripts/check_locales.py` covers what that one leaves out — the VS Code manifest strings (`package.nls*.json`) and the `aiia.*` keys the Web UI and the extension share — and `ci_gate.py` runs both
  - Version check: `uv run python scripts/bump_version.py --check --from-pyproject`
- VSCode extension: `npm run vscode:check` (Linux/headless: `xvfb-run -a npm run vscode:check`)
  - If you use `fnm` and `node` is unavailable in non-interactive shells: `fnm exec --using v24.14.0 -- npm run vscode:check`
  - Note: `vscode:check` includes packaging and will generate a `.vsix` under `packages/vscode/` (gitignored)
    - If you run it via `uv run python scripts/ci_gate.py --with-vscode`: the script will automatically clean `.vsix` before/after running (avoid CI/workspace pollution)
    - If you run `npm run vscode:check` manually: please clean it after finishing tests: `rm -f packages/vscode/*.vsix`

### Release (tag triggers GitHub Actions)

- One-command version sync (without the `v` prefix): `uv run python scripts/bump_version.py X.Y.Z`
  - Updates: `pyproject.toml` / `uv.lock` / `package.json` / `package-lock.json` / `packages/vscode/package.json` / `.github/ISSUE_TEMPLATE/bug_report.yml` / `CITATION.cff`
  - `CITATION.cff` gets its `version` and its `date-released`. The date is the one in the `## [X.Y.Z] - YYYY-MM-DD` heading of `CHANGELOG.md`, so promote `[Unreleased]` to that heading first; with no such heading the script leaves the date alone and warns on stderr (promote, then run it again)
  - Optional: `--ci-gate --with-vscode` (runs a local CI Gate after syncing)
- `git commit -m "<type>: <message>"`
- `git tag -a vX.Y.Z -m "vX.Y.Z"`
- **Pre-push gate (R19.1)**: `make release-check` (≡ `uv run python scripts/check_tag_push_safety.py`)
  - GitHub silently drops `push.tags` webhook events when more than 3 tags are pushed in a single push (see `actions/runner#3644`). If you accumulated, e.g., `v1.5.20 / v1.5.21 / v1.5.23 / v1.5.24` locally and ran `git push --follow-tags`, the push **succeeds** but `release.yml` never fires — PyPI / GitHub Release / Open VSX publishes are silently skipped, and no error is reported anywhere.
  - This gate counts unpushed `v*.*.*` tags vs `git ls-remote --tags origin` and fails (exit 1) if there are 4+. Run it **before** `git push --follow-tags origin main`.
- `git push --follow-tags origin main`
  - If `make release-check` reported 4+ unpushed tags, push them one at a time instead: `git push origin v1.5.24` (per-tag pushes don't hit the 3-tag webhook limit).
- If the release pipeline fails: **fix it, bump the patch version, and create a new tag** (e.g. `v1.4.17` → `v1.4.18`). Do not move/retag an already published tag.

### Post-release (online acceptance)

- GitHub Actions: ensure `Tests` / `VSCode Extension (Lint/Test)` / `Release` are all Success
  - [GitHub Actions](https://github.com/XIADENGMA/ai-intervention-agent/actions)
  - Suggested commands:
    - `gh run list --limit 20`
    - `gh run watch <run-id> --exit-status`
- PyPI: ensure `ai-intervention-agent` latest version is `X.Y.Z`
  - [PyPI project](https://pypi.org/project/ai-intervention-agent/)
  - Optional: `python3 -c "import json,urllib.request; print(json.load(urllib.request.urlopen('https://pypi.org/pypi/ai-intervention-agent/json'))['info']['version'])"`
- Open VSX: ensure `xiadengma.ai-intervention-agent` latest version is `X.Y.Z`
  - [Open VSX extension](https://open-vsx.org/extension/xiadengma/ai-intervention-agent)
  - Optional: `python3 -c "import json,urllib.request; print(json.load(urllib.request.urlopen('https://open-vsx.org/api/xiadengma/ai-intervention-agent')).get('version',''))"`
- GitHub Releases: ensure the tag has release assets (`.whl` / `.tar.gz` / `.vsix`)
  - [GitHub Releases](https://github.com/XIADENGMA/ai-intervention-agent/releases)
  - Optional: `gh release view vX.Y.Z`
