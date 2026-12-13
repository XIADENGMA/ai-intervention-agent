# Release recovery

> **Publishing is deferred.** `.github/workflows/release.yml` builds the Rust binary into wheels and publishes them, but it has not run on GitHub yet. Run it once by hand before the first tag (see [Before the first tag](#before-the-first-tag)). The `macos-x86_64` and `windows-x86_64` legs have not run anywhere else. The steps that still hold for a version bump are under [Release](workflow.md#release) in `workflow.md`.

What to do when pushing `v*.*.*` starts `.github/workflows/release.yml` and a job fails or only part of the release ships. Chinese mirror: [`release-recovery.zh-CN.md`](release-recovery.zh-CN.md).

`release.yml` jobs and the job each one waits for:

1. **Tests (test.yml)**: waits for nothing. It calls the whole `Tests` workflow: fmt, clippy (for the host, for wasm32 and for the Windows target), rustdoc (for the host and for wasm32), test, contract, ui and tools.
2. **ui**: waits for nothing. It builds the page again with no cache (`cargo xtask build-ui`, `size-gate`, `lottie-scan`) and uploads it as `release-page`. The wheels take this page, not the one of the `Tests` run.
3. **Wheel (linux-x86_64, linux-aarch64, macos-arm64, macos-x86_64, windows-x86_64)**: five legs, each waits for `ui`. A leg builds one wheel (the Linux legs in a `manylinux_2_28` container, so the binary needs glibc 2.28), installs it into a new virtual environment and runs `packaging/pypi/smoke_wheel.py`: `--version`, `--print-config`, the page and its WebAssembly file, and, except on Windows, a real MCP client. It uploads `wheel-<platform>`.
4. **Build (wheels + VSIX)**: needs `Tests (test.yml)` and all five legs. In this order, `scripts/bump_version.py --check`, a check that `dist` holds exactly the five wheels of this package and that their version is the tag, `twine check`, `npm ci`, `cargo-audit audit`, `scripts/dependency_audit.py --gate release`, and `npm run vscode:check` (tests and VSIX, under `xvfb-run`). Uploads `dist` and `vsix`.
5. **Publish to PyPI (Trusted Publisher)**: needs Build. Uploads `dist/*` with attestations.
6. **Publish VSCode Extension to Open VSX**: needs Build, so it runs next to the PyPI job, not after it. `npx --yes ovsx@0.10.9 publish` (Open VSX only).
7. **Create GitHub Release**: needs the PyPI job only; it does not wait for Open VSX. Draft, upload the five wheels, the VSIX, and `ai-intervention-agent-<version>.sigstore.json`, verify sha256, publish. The notes are the `CHANGELOG.md` section of the tag (`scripts/release_notes.py`), then the notes that GitHub generates (`--generate-notes`). If the section is missing, the Release has only the generated notes.

Rule: once PyPI or Open VSX accepts a version, that number is burned. Do not upload the same version again. Bump the patch instead.

The wheels have no source distribution beside them. A platform that has no wheel (Linux with musl libc, for example) cannot install this release. `pip` and `uvx` skip it without a message and install the earlier Python release 1.9.2 instead, because that release is one wheel for every platform. That needs Python 3.11 or newer, as release 1.9.2 does: an older Python gets an error (pip says `requires a different Python`, uv says `No solution found when resolving dependencies`), and nothing is installed. A request for this exact version fails with an error. Neither command builds from source. A user on such a platform builds the binary with `cargo install` (see the README).

## Before the first tag

Do this once. The workflow has not run on GitHub yet, and the `macos-x86_64` and `windows-x86_64` legs have not run anywhere. A run by hand publishes nothing, because the publish jobs run on a tag push only.

```bash
gh workflow run release.yml --ref <branch>
gh run watch
```

A green run shows that every wheel builds, installs into a new virtual environment, starts, and serves the page. If a leg fails, the log of that leg names the step that stopped. Fix the cause, push, and run it again. When the run is green, look at one wheel yourself:

```bash
gh run download <run-id> --name wheel-linux-x86_64 --dir wheel
uvx --from wheel/*.whl ai-intervention-agent --version
```

Then read the names of the two macOS wheels. They are in the log of the Build job (the line `ls -l dist`), and `gh run download <run-id> --name wheel-macos-arm64` fetches one. The wheel-set check accepts any deployment target in them (`macosx_*_arm64`, `macosx_*_x86_64`), because no run on a GitHub runner has shown which one the runners give. A wheel tagged `macosx_15_0` does not install on macOS 14. The wheel that the Mac built for the first check is `macosx_11_0_arm64`. When the run is green, put the two tags that it shows into the `expected` list of the wheel-set check in the `build` job of `release.yml` and into `tests/test_wheel_recipe_and_matrix_agree.py` (its table of tags and its example file names), and drop this paragraph.

## Tests, a wheel or Build failed (no publish ran)

**Detect:** `Tests (test.yml)`, a `Wheel (...)` job or `Build (wheels + VSIX)` is red. PyPI, Open VSX, and GitHub Release show skipped. No Release exists.

**Fix:** Read the log of the red job first. `gh run rerun <run-id> --failed` runs the failed jobs again, and the jobs after them follow: use it when the cause was the runner or the network. A failed smoke test prints one line per check, `ok` or `FAIL`. A `FAIL` with `GET / answered 503` means the wheel holds no page: look at the `ui` job and its `release-page` artifact.

When the cause is in the code, fix it on `main`, then delete the tag and tag again. This is safe because nothing was published.

```bash
gh run view <run-id> --log-failed | head -200
make ci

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

`cargo-audit audit` fails the Build job on a vulnerability in `Cargo.lock`. Raise the crate (`cargo update -p <crate>`), then run `make ci`. A notice that is not a vulnerability (unmaintained, yanked) does not fail the job. `.cargo/audit.toml` lists the two notices that were read and accepted, each with its reason.

## Build passed, a publish job failed

**Detect:** Build green; PyPI and/or Open VSX red. A published Release may or may not exist.

**Fix:** Look at what the registries hold for the version before you re-run anything. PyPI and Open VSX never take the same file or version twice, not even after a delete, and `release.yml` does not skip files that are already there. A re-run of a publish job helps only when its registry holds nothing for the version.

```bash
curl -fsS https://pypi.org/pypi/ai-intervention-agent/X.Y.Z/json | jq -r '.urls[].filename'
curl -fsS -o /dev/null -w '%{http_code}\n' https://open-vsx.org/api/xiadengma/ai-intervention-agent/X.Y.Z
```

PyPI lists one file name for each wheel it holds, and answers 404 when it holds none. Open VSX answers 200 when the version is there and 404 when it is not.

If the PyPI job is red, read what PyPI holds:

- **PyPI holds no wheel**: the job stopped before the upload. This is a transient failure. Re-run the failed jobs:

  ```bash
  gh run rerun <run-id> --failed
  ```

  This runs every red job again, the Open VSX job too. Use it only when Open VSX holds nothing as well. When Open VSX answers 200, run the PyPI job alone (see **To run one job** below).

- **PyPI holds some of the five wheels**: the version is burned and its set is not whole. A re-run fails with `File already exists`. Yank the version in the PyPI web page (manage the project, open the release, Options, Yank), so that `pip` and `uvx` skip it and keep the last whole release. Then bump the patch and release again.
- **PyPI holds all five wheels**: the upload is done. Do not re-run `Publish to PyPI`. `Create GitHub Release` waits for that job and did not start. Check with `gh release view vX.Y.Z`, and when it finds no Release, make one by hand (the **Manual Release** block in the next section).

If the Open VSX job is red, the same rule holds for its registry. It does not depend on PyPI, so the PyPI job may be green:

- **Open VSX answers 404**: run that job again alone (see **To run one job** below), or publish by hand (below). **It answers 200**: the VSIX is there, and nothing is left to do.

**Both jobs red.** Decide for PyPI first, because a partial upload there ends the release number. When PyPI holds some of the five wheels, yank the version as its bullet says, bump the patch and tag again. Do not re-run the Open VSX job and do not publish the old VSIX by hand: the new tag publishes the VSIX again with the new number. In the other two cases, follow the PyPI bullet for PyPI and the Open VSX bullet for Open VSX.

**To run one job.** `gh run rerun <run-id> --failed` runs every red job again. To run one job, give its id (the `databaseId`, not the number in the address of the job page):

```bash
gh run view <run-id> --json jobs --jq '.jobs[] | {name, databaseId}'
gh run rerun <run-id> --job <job-id>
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
gh attestation verify ./ai_intervention_agent-X.Y.Z-py3-none-manylinux_2_28_x86_64.whl \
  --repo XIADENGMA/ai-intervention-agent
gh attestation verify ./ai_intervention_agent-X.Y.Z-py3-none-manylinux_2_28_x86_64.whl \
  --bundle ./ai-intervention-agent-X.Y.Z.sigstore.json \
  --repo XIADENGMA/ai-intervention-agent \
  --signer-workflow XIADENGMA/ai-intervention-agent/.github/workflows/release.yml
```

`gh release verify` reports no attestations for older releases. That is expected.

## Pre-tag-push checklist

Run locally before `git push v*.*.*`. The `Tests` workflow runs when a commit reaches `main`, not when you push a tag. The release calls it again as its first job, and nothing is published until it is green, so a red commit no longer reaches PyPI. It still leaves a red `Release` run and a tag to move (v1.7.2 retagged `36222a3` → `35f9671` after a docs check miss), and this checklist saves that.

Install once: `make install-hooks` (`pre-commit install --hook-type pre-commit --hook-type pre-push`). The pre-push hook runs `check_tag_push_safety.py`. Bypass: `git push --no-verify`.

Run `export UV_FROZEN=1` first and keep it set in this shell. With it, every `uv` command below reads `uv.lock` and never writes it. Without it, a uv config that makes a PyPI mirror the default index rewrites the whole lock into mirror URLs, and `git add -A` puts that rewrite into the release commit. The `check-uv-lock-is-public` pre-commit hook stops such a commit.

```bash
git fetch --all --tags --prune
git checkout main
git pull --ff-only origin main
git status --short

make ci
cargo xtask contract mcp-verify --slow
make dependency-audit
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

# A Rust crate: raise that one crate in Cargo.lock.
cargo update -p <crate>
cargo audit --no-yanked
uv run --frozen python scripts/yanked_crates.py

# A Python development tool:
env -u UV_FROZEN uv lock --default-index https://pypi.org/simple --upgrade-package <pkg>
uv sync --dev
uv run pytest -W error -q

make ci

git commit -m ":lock: security(deps): bump <pkg> ..."
git push origin main
uv run python scripts/bump_version.py X.Y.<Z+1>
```

Dependabot opens security PRs immediately; merge by hand. Routine updates run monthly. No workflow auto-merges Dependabot PRs.

## Related entry points

- `make release-check` / `make release-check-cve`: `scripts/check_tag_push_safety.py` (`--check-cve` is opt-in)
- `make dependency-audit`: npm audit, then `cargo audit --no-yanked`, then `scripts/yanked_crates.py` (needs `cargo install cargo-audit --locked`)
- `scripts/bump_version.py`: version sync; warns on empty `[Unreleased]`; sets `CITATION.cff` `date-released` from the changelog heading
- `scripts/release_notes.py`: prints the `CHANGELOG.md` section that becomes the text of the GitHub Release page
- `packaging/pypi/`: the wheel recipe (`pyproject.toml`), the Linux container build (`build_manylinux.sh`) and the smoke test (`smoke_wheel.py`)
- [`docs/release-checklist.md`](release-checklist.md): ordered cut-release steps
