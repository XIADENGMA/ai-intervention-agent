# Release checklist

> **Publishing is deferred.** This checklist describes the release of the Python package. No workflow publishes the Rust binary, and `.github/workflows/release.yml` still describes the Python release. The checklist stays as the record of that flow, and some commands in it need the Python product, which the cutover removes. The steps that still hold for a version bump are under [Release](workflow.md#release) in `workflow.md`.

Run these steps in order before you push tag `vX.Y.Z`. Each step lists one command and what you should see when it succeeds.

Run `export UV_FROZEN=1` first and keep it set for the whole checklist. With it, every `uv` command below reads `uv.lock` and never writes it. Without it, a uv config that makes a PyPI mirror the default index rewrites the whole lock into mirror URLs, and `git add -A` puts that rewrite into the release commit. The `check-uv-lock-is-public` pre-commit hook stops such a commit.

## 1. Changelog

```sh
uv run python scripts/check_changelog_freshness.py --strict
```

Exit code 0. If it reports drift, update `CHANGELOG.md` first.

Promote `[Unreleased]` to `## [X.Y.Z] - YYYY-MM-DD` and add a new `[Unreleased]` section above it with one placeholder bullet under `### Changed`. The freshness check fails on an empty `[Unreleased]` section while commits exist after the latest tag. Keep the placeholder bullet until the tag exists.

The Release page shows the `[X.Y.Z]` section as its text, above the notes that GitHub generates. Read it the way the page will show it:

```sh
uv run python scripts/release_notes.py vX.Y.Z
```

The command exits 1 when the section is missing or empty. The workflow then still publishes the Release, with only the generated notes.

## 2. Tests

```sh
uv run pytest --timeout=60
```

0 failures and 0 errors. Skips are fine only if they predate this release.

## 3. Generated and static assets

Pre-commit runs the `--check` form of the minify, precompress, pseudo-locale and API docs generators, and fails when an output is stale. It does not check zh-TW. Run the commands by hand if the release commit skipped hooks, or when a check fails.

```sh
uv run python scripts/minify_assets.py
uv run python scripts/precompress_static.py
uv run python scripts/gen_zhtw_from_zhcn.py --all --check
uv run python scripts/gen_pseudo_locale.py
uv run python scripts/generate_docs.py --lang en
uv run python scripts/generate_docs.py --lang zh-CN
```

`gen_zhtw_from_zhcn.py --check` exits 0 when zh-TW has every key. Without `--check`, missing keys are added from zh-CN.

## 4. Version bump

Promote the changelog heading in step 1 first. `scripts/bump_version.py` reads `## [X.Y.Z] - YYYY-MM-DD` and sets `CITATION.cff` `date-released` from that date. Without the heading it bumps versions only and warns on stderr.

```sh
uv run python scripts/bump_version.py X.Y.Z --dry-run  # preview: same checks and warnings, writes nothing
uv run python scripts/bump_version.py X.Y.Z
uv run python scripts/bump_version.py --check
```

The script updates `pyproject.toml`, `uv.lock`, `package.json`, `package-lock.json` (three `version` fields: the top one, `packages[""]` and `packages["packages/vscode"]`), `packages/vscode/package.json`, `CITATION.cff` (`version` and `date-released`), and `.github/ISSUE_TEMPLATE/bug_report.yml` (`placeholder: e.g. X.Y.Z`).

If `npm install` fails silently under fnm lazy-load, patch the three `version` fields in `package-lock.json` by hand for a metadata-only bump. Do not hand-patch when dependencies changed.

Commit the bump on `main`.

## 5. Tag

```sh
git tag -a vX.Y.Z -m "Release vX.Y.Z"
```

Use an annotated tag so `git tag -n` shows the message.

```sh
uv run python scripts/check_changelog_freshness.py --strict
uv run pytest --timeout=60
```

Both pass with HEAD at the tag. If tests fail, fix in a new commit. Do not move the tag with `git tag -f`.

## 6. Push

```sh
make release-check    # same as: uv run python scripts/check_tag_push_safety.py
```

Exit 0. This blocks a push when four or more `v*.*.*` tags exist locally but not on `origin` (GitHub may drop tag webhooks). Use `make release-check-cve` to also block on open critical or high Dependabot alerts (`--check-cve`, needs `gh auth login`).

```sh
git push --follow-tags origin main
```

If `make release-check` reported four or more unpushed tags, push one tag at a time: `git push origin vX.Y.Z`.

Watch Actions until `Tests` and `Release` finish green. Confirm PyPI, Open VSX, and the GitHub Release for `vX.Y.Z`. The Open VSX job publishes only when the repository has the `OPEN_VSX_TOKEN` secret. Without it, the job skips and prints a notice.

## 7. If a published release is bad

Do not delete the public tag. Ship `X.Y.Z+1` with a `### Fixed` entry. Yank on PyPI only when the build is dangerous.
