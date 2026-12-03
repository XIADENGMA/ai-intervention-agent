# Release recovery

> **Publishing is deferred.** This page describes the release of the Python package. No workflow publishes the Rust binary, and `.github/workflows/release.yml` still describes the Python release. The page stays as the record of that flow, and some commands in it need the Python product, which the cutover removes. The steps that still hold for a version bump are under [Release](workflow.md#release) in `workflow.md`.

What to do when pushing `v*.*.*` starts `.github/workflows/release.yml` and a job fails or only part of the release ships. Chinese mirror: [`release-recovery.zh-CN.md`](release-recovery.zh-CN.md).

`release.yml` jobs and the job each one waits for:

1. **Build (sdist + wheel)**: in this order, `scripts/bump_version.py --check`, `scripts/ci_gate.py --ci --skip-version-check`, `uv build`, `twine check`, `npm ci`, `scripts/dependency_audit.py --gate release`, and `npm run vscode:check` (tests and VSIX, under `xvfb-run`). Uploads `dist` and `vsix`.
2. **Publish to PyPI (Trusted Publisher)**: needs Build. Uploads `dist/*` with attestations.
3. **Publish VSCode Extension to Open VSX**: needs Build, so it runs next to the PyPI job, not after it. `npx --yes ovsx@0.10.9 publish` (Open VSX only).
4. **Create GitHub Release**: needs the PyPI job only; it does not wait for Open VSX. Draft, upload sdist, wheel, VSIX, and `ai-intervention-agent-<version>.sigstore.json`, verify sha256, publish. The notes are the `CHANGELOG.md` section of the tag (`scripts/release_notes.py`), then the notes that GitHub generates (`--generate-notes`). If the section is missing, the Release has only the generated notes.

Rule: once PyPI or Open VSX accepts a version, that number is burned. Do not upload the same version again. Bump the patch instead.

## Build job failed (no publish ran)

**Detect:** `Build (sdist + wheel)` is red. PyPI, Open VSX, and GitHub Release show skipped. No Release exists.

**Fix:** Fix the cause on `main`, then delete the tag and tag again. This is safe because nothing was published.

```bash
gh run view <run-id> --log-failed | head -200
uv run python scripts/ci_gate.py

git checkout main
# commit fix
git push origin main

git push --delete origin vX.Y.Z
git tag -d vX.Y.Z

git tag -a vX.Y.Z -m "release vX.Y.Z (retry after CI fix)"

uv run python scripts/check_tag_push_safety.py
# optional: make release-check-cve  (--check-cve)

git push origin vX.Y.Z
```

## Build passed, a publish job failed

**Detect:** Build green; PyPI and/or Open VSX red. A published Release may or may not exist.

**Fix:** Do not reuse the version if PyPI already has it.

**Transient failure**: re-run failed jobs only:

```bash
gh run rerun <run-id> --failed
```

**Manual Open VSX** (when re-run is not available):

```bash
gh run download <run-id> --name vsix --dir vsix
npx --yes ovsx@0.10.9 verify-pat xiadengma -p "$OVSX_TOKEN"
npx --yes ovsx@0.10.9 publish -p "$OVSX_TOKEN" vsix/*.vsix
```

`OVSX_TOKEN` holds your Open VSX token. The CI job reads it from the repository secret `OPEN_VSX_TOKEN`.

**Broken VSIX (not transient)**: either ship PyPI-only and document the gap in `CHANGELOG.md`, or bump to the next patch, fix the extension, and tag again. See [`docs/troubleshooting.md`](troubleshooting.md) for Open VSX `displayName` and ovsx pin issues.

## All publish jobs passed, Create GitHub Release failed

**Detect:** PyPI green; `Create GitHub Release` red. Open VSX may be green, red, or still running, because this job does not wait for it.

**Fix:** Re-run that job. It does not publish to PyPI or Open VSX again. Its first step inspects the Release for this tag.

The step names in `release.yml` are in Chinese. The job behaves like this:

- Draft already exists: delete it (`gh release delete vX.Y.Z --yes`), then re-run.
- Attestation or bundle verify failed: re-run (nothing published yet).
- Upload or the check before publishing failed: delete the draft, if there is one, and re-run.
- Cleanup failed after publish: re-run (skips attestation and publish).

**Manual Release** if re-run cannot work:

```bash
gh run download <run-id> --name dist --dir dist
gh run download <run-id> --name vsix --dir vsix

uv run python scripts/release_notes.py vX.Y.Z > release-notes.md
gh release create vX.Y.Z --verify-tag --title vX.Y.Z \
  --notes-file release-notes.md --generate-notes \
  dist/* vsix/*.vsix
```

If `release_notes.py` exits 1, the tag has no usable `CHANGELOG.md` section. Leave out the first line and `--notes-file release-notes.md`.

Attach every file in one command when release immutability is on. A hand-made Release has no `ai-intervention-agent-<version>.sigstore.json` from CI.

## Release immutability

With **Enable release immutability** (repo Settings → Releases), a published Release locks its tag and assets. The job builds a draft, uploads all files, checks names and sha256, then publishes. Re-runs must not use `--clobber` on a published Release.

Check downloads with `gh`:

```bash
gh release verify vX.Y.Z --repo XIADENGMA/ai-intervention-agent
gh attestation verify ./ai_intervention_agent-X.Y.Z-py3-none-any.whl \
  --repo XIADENGMA/ai-intervention-agent
gh attestation verify ./ai_intervention_agent-X.Y.Z-py3-none-any.whl \
  --bundle ./ai-intervention-agent-X.Y.Z.sigstore.json \
  --repo XIADENGMA/ai-intervention-agent \
  --signer-workflow XIADENGMA/ai-intervention-agent/.github/workflows/release.yml
```

`gh release verify` reports no attestations for older releases. That is expected.

## Pre-tag-push checklist

Run locally before `git push v*.*.*`. The `Tests` workflow runs when a commit reaches `main`, not when you push a tag. If the commit and the tag arrive together, `Tests` and `Release` start at the same time, and a failed `Tests` run can leave a red tag (v1.7.2 retagged `36222a3` → `35f9671` after a docs check miss).

Install once: `make install-hooks` (`pre-commit install --hook-type pre-commit --hook-type pre-push`). The pre-push hook runs `check_tag_push_safety.py`. Bypass: `git push --no-verify`.

Run `export UV_FROZEN=1` first and keep it set in this shell. With it, every `uv` command below reads `uv.lock` and never writes it. Without it, a uv config that makes a PyPI mirror the default index rewrites the whole lock into mirror URLs, and `git add -A` puts that rewrite into the release commit. The `check-uv-lock-is-public` pre-commit hook stops such a commit.

```bash
git fetch --all --tags --prune
git checkout main
git pull --ff-only origin main
git status --short

uv run ruff check .
uv run ruff format --check .
uv run ty check .

uv run python scripts/generate_docs.py --lang en --check
uv run python scripts/generate_docs.py --lang zh-CN --check

uv run pytest -q
env -u UV_FROZEN uv lock --check --default-index https://pypi.org/simple   # --check refuses the freeze; the index keeps a mirror from calling the lock outdated

uv run python scripts/check_tag_push_safety.py
make release-check-cve   # optional CVE gate

rg -n -A1 '^## \[Unreleased\]' CHANGELOG.md | head -5

uv run python scripts/bump_version.py X.Y.Z

git add -A
pre-commit run --all-files
git commit -m ":bookmark: chore(release): vX.Y.Z"

git tag -a vX.Y.Z -m "vX.Y.Z: summary"

git log --oneline -1 vX.Y.Z
git show vX.Y.Z --stat | head -30

git push --follow-tags origin main

gh run watch
```

### Retag window

Force-retag is safe only when no PyPI or Open VSX publish succeeded, no GitHub Release is **published** (drafts can be deleted), and less than **30 minutes** passed since the bad push. v1.6.3 and v1.7.2 used this pattern.

```bash
git checkout main
# fix, commit, push

git tag -d vX.Y.Z
git push origin :refs/tags/vX.Y.Z

git tag -a vX.Y.Z -m "vX.Y.Z: summary (retag within 30 minutes, no publish ran)"

git push origin vX.Y.Z
gh run watch
```

After **30 minutes**, or after any publish job succeeds, bump patch and document the skipped version in `CHANGELOG.md`.

## Security dependency release

`uv lock` is the one command here that writes `uv.lock`. `env -u UV_FROZEN` lifts the freeze for it, and `--default-index` keeps the address of a PyPI mirror out of the file.

```bash
gh api repos/$OWNER/$REPO/dependabot/alerts --jq \
  '.[] | select(.state == "open") | {pkg: .security_vulnerability.package.name, severity: .security_vulnerability.severity, ghsa: .security_advisory.ghsa_id}'

env -u UV_FROZEN uv lock --default-index https://pypi.org/simple --upgrade-package <pkg>
uv sync --dev
uv run pytest -W error -q
uv run python scripts/ci_gate.py

git commit -m ":lock: security(deps): bump <pkg> ..."
git push origin main
uv run python scripts/bump_version.py X.Y.<Z+1>
```

Dependabot opens security PRs immediately; merge by hand. Routine updates run monthly. No workflow auto-merges Dependabot PRs.

## Related entry points

- `make release-check` / `make release-check-cve`: `scripts/check_tag_push_safety.py` (`--check-cve` is opt-in)
- `scripts/bump_version.py`: version sync; warns on empty `[Unreleased]`; sets `CITATION.cff` `date-released` from the changelog heading
- `scripts/release_notes.py`: prints the `CHANGELOG.md` section that becomes the text of the GitHub Release page
- [`docs/release-checklist.md`](release-checklist.md): ordered cut-release steps
