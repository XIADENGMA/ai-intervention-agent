# Release checklist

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
make ci
cargo xtask contract mcp-verify --slow
make dependency-audit
```

`make ci` runs the jobs of `test.yml` (fmt, clippy for the host, wasm32 and the Windows target, rustdoc for the host and wasm32, the page build and its size gate, `cargo test`, the contract replay, and the Python tools with the whole pytest suite). It needs the wasm tools and mingw-w64: `make help` names them. The second command adds the MCP scenarios that take many seconds, which CI runs on `main`. `make dependency-audit` runs the npm audit, then `cargo audit --no-yanked`, then `scripts/yanked_crates.py` (install cargo-audit with `cargo install cargo-audit --locked`).

0 failures and 0 errors, and no warning in the output. Skips are fine only if they predate this release.

If `release.yml`, `packaging/pypi` or the Rust toolchain changed since the last release, also run the workflow by hand and wait until it is green. It publishes nothing: see [Try the workflow without publishing](release-recovery.md#try-the-workflow-without-publishing).

## 3. Generated and static assets

`make ci` runs the `--check` form of the minify, precompress, pseudo-locale, i18n type and PWA icon generators, and fails when an output is stale. It does not check zh-TW. Run the commands by hand when a check fails.

```sh
uv run python scripts/minify_assets.py
uv run python scripts/precompress_static.py
uv run python scripts/gen_zhtw_from_zhcn.py --all --check
uv run python scripts/gen_pseudo_locale.py
uv run python scripts/gen_i18n_types.py
uv run python scripts/generate_pwa_icons.py
```

`gen_zhtw_from_zhcn.py --check` exits 0 when zh-TW has every key. Without `--check`, missing keys are added from zh-CN.

## 4. Version bump

```sh
uv run python scripts/bump_version.py X.Y.Z --dry-run  # preview: same checks and warnings, writes nothing
uv run python scripts/bump_version.py X.Y.Z
uv run python scripts/bump_version.py --check
```

The script updates `Cargo.toml` (`version` under `[workspace.package]`), `Cargo.lock` (the entries of the workspace crates), `pyproject.toml`, `uv.lock`, `package.json`, `package-lock.json` (three `version` fields: the top one, `packages[""]` and `packages["packages/vscode"]`), `packages/vscode/package.json`, and `.github/ISSUE_TEMPLATE/bug_report.yml` (`placeholder: e.g. X.Y.Z`). The wheel recipe `packaging/pypi/pyproject.toml` holds no version: maturin reads it from `Cargo.toml`.

If `npm install` fails silently under fnm lazy-load, patch the three `version` fields in `package-lock.json` by hand for a metadata-only bump. Do not hand-patch when dependencies changed.

The script does not touch the prose of the README. Its quick start leads with `uvx ai-intervention-agent`, names the five platforms that have a wheel (Linux x86_64 and aarch64 with glibc 2.28 or newer, macOS arm64 and x86_64, Windows x86_64), and keeps the build from source for every other platform. It also says why a platform without a wheel does not move: there is no sdist, so pip and uv skip the new release without an error and keep the earlier Python release 1.9.2 when the Python in use is 3.11 or newer. Keep `README.md` and `README.zh-CN.md` in step with the wheel matrix of `release.yml` when either changes.

Commit the bump on `main`.

## 5. Tag

```sh
git tag -a vX.Y.Z -m "Release vX.Y.Z"
```

Use an annotated tag so `git tag -n` shows the message.

```sh
uv run python scripts/check_changelog_freshness.py --strict
make ci
```

Both pass with HEAD at the tag. If tests fail, fix in a new commit. Do not move the tag with `git tag -f`.

## 6. Push

```sh
make release-check    # same as: uv run python scripts/check_tag_push_safety.py
```

Exit 0. This blocks a push when four or more `v*.*.*` tags exist locally but not on `origin` (GitHub may drop tag webhooks). Use `make release-check-cve` to also block on open critical or high Dependabot alerts (`--check-cve`, needs `gh auth login`).

`main` takes a commit only after the check `tools` has passed on it (see [Landing a commit on `main`](workflow.md#landing-a-commit-on-main)). Push the release commit to `develop` first and wait for the green check.

```sh
git push origin HEAD:develop    # starts Tests; wait until the job `tools` is green
git push --follow-tags origin main
```

If `make release-check` reported four or more unpushed tags, push one tag at a time: `git push origin vX.Y.Z`.

Watch Actions until `Tests` (on `main`) and `Release` finish green. `Release` runs `Tests` again as its first job and builds five wheels from a cold start, so it takes the longest. Each wheel leg has a limit of 45 minutes. Then confirm PyPI, Open VSX, and the GitHub Release for `vX.Y.Z`. The Open VSX job publishes only when the repository has the `OPEN_VSX_TOKEN` secret. Without it, the job skips and prints a notice.

## 7. Check the package that was published

On a computer with no checkout and no Rust, as soon as PyPI shows the version:

```sh
uvx ai-intervention-agent@X.Y.Z --version
```

It prints `X.Y.Z`. If uv finds no such version right after the release, add `--refresh` to skip its cached index. If your uv config makes a PyPI mirror the default index, the mirror can stay behind PyPI for more than ten minutes, and `--refresh` does not help: add `--default-index https://pypi.org/simple` to ask PyPI itself. The package holds one executable and no Python code, so this run proves the wheel of this computer's platform and nothing else.

## 8. If a published release is bad

Do not delete the public tag. Ship `X.Y.Z+1` with a `### Fixed` entry. Yank on PyPI when the build is dangerous, or when PyPI holds only some of the five wheels (see [Build passed, a publish job failed](release-recovery.md#build-passed-a-publish-job-failed)). A build that is only buggy stays up.
