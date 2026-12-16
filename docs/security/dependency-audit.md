# Dependency security audit

`scripts/dependency_audit.py` is the one entry point for the npm dependency security check on a developer machine, in a pull request, and at release time. It audits the npm lockfile only. The Rust crates are audited by `cargo audit`, a separate command (see [Rust crates](#rust-crates)). Nothing audits the Python tools. See [What the gate does not audit](#what-the-gate-does-not-audit).

```bash
uv run python scripts/dependency_audit.py --gate local
uv run python scripts/dependency_audit.py --gate pr
uv run python scripts/dependency_audit.py --gate release
```

`make dependency-audit` runs the local form, then `cargo audit --no-yanked`, then `scripts/yanked_crates.py`. The `tools` job of `.github/workflows/test.yml` runs the `pr` form. The `build` job of `.github/workflows/release.yml` runs the `release` form and `cargo-audit audit`. Every run of the script ends with this note, so that nobody reads a pass as a result for the Rust crates:

```text
[dependency-audit] gate=local
[dependency-audit] PASS: npm audit has no unaccepted findings
[dependency-audit] NOTE: Rust crates (Cargo.lock) are not audited by this script. `make dependency-audit` runs `cargo audit --no-yanked` and `scripts/yanked_crates.py`. The release workflow runs `cargo-audit audit`. A pass here says nothing about them.
```

## Gate levels

| Context | Command | Result |
| --- | --- | --- |
| Local development | `--gate local` | Fails on npm findings that are not accepted. Accepted npm dev-tool findings print a warning. |
| Pull request | `--gate pr`, plus GitHub Dependency Review | Fails on findings that are not accepted. Dependency Review also blocks new moderate-or-higher vulnerable dependencies that the PR adds. |
| Release | `--gate release` | Fails on npm findings that are not accepted, before any artifact is published. Accepted npm dev-tool findings must stay documented here and must not appear in the VS Code package dry-run. |

The three levels run the same checks. The `--gate` value only labels the output. When the script accepts an npm finding, every level prints a warning and checks the package dry-run.

## npm audit

The script runs `npm audit --audit-level=moderate --json` against the root lockfile. The audit is clean today, and no finding is accepted.

The script has no exception for `@vscode/test-cli`, `diff`, or `serialize-javascript`. A new advisory on any of them fails the gate. `mocha` keeps only the exception for the `brace-expansion` chain, described under [The exception valve](#the-exception-valve). A `mocha` finding that comes through `diff` or `serialize-javascript` fails the gate.

### Overrides

The root `package.json` holds `overrides` that keep dev-toolchain packages at patched versions: `flatted`, `serialize-javascript`, `diff`, `glob` (`^14.0.6`), `minimatch` (`^11.0.8`) and `semver` (`^7.8.6`). `mocha`, `@vscode/test-cli`, `c8` (through `test-exclude`) and `eslint` ask for older majors, so `npm update` cannot move the nested copies. `@vscode/test-electron` and `make-dir` ask for `semver ^7.6.2` and `^7.5.3`; the lock stayed at 7.7.4 until GHSA-rfgr-cjwv-66j6 (fixed in 7.8.6).

The overrides are not exceptions. The audit stays clean with them, and the gate still fails when a new advisory reaches a package they do not cover.

After you raise an override floor, run `npm update <package> --package-lock-only`. With npm 12.2, `npm install --package-lock-only` kept the old locked copy when only the override changed. A test fails when a locked copy sits below its floor.

Remove the `glob`, `minimatch` and `semver` overrides when one of these is true:

- Every consumer above asks for `glob >=14.0.6`, `minimatch >=11.0.8` and `semver >=7.8.6` itself.
- `npm audit` stops reporting `GHSA-3g3m-2fjr-6pw4` and `GHSA-qxr8-q827-836c` (`glob`), `GHSA-g3hv-75wg-m249`, `GHSA-cf2h-pxjq-68xw`, `GHSA-c859-jr93-m5j4` and `GHSA-hqmv-qgp3-jx75` (`minimatch`), and `GHSA-rfgr-cjwv-66j6` (`semver`) on the tree without overrides.

If a consumer breaks on `glob` 14, `minimatch` 11 or `semver` 7.8.6, pin that consumer to a patched copy it supports. Otherwise, add an exception to the script and describe it on this page.

### The exception valve

The script keeps one narrow exception for the `brace-expansion` dev-toolchain chain: `brace-expansion`, `minimatch`, `glob`, `mocha`, `eslint`, `@eslint/config-array` and `@eslint/eslintrc`.

A finding on one of these packages is accepted only when both conditions hold:

- Every advisory it carries is `GHSA-3jxr-9vmj-r5cp`, `GHSA-mh99-v99m-4gvg` or `GHSA-rgw5-rvv9-x895`, or the finding is a transitive marker that points at the chain.
- `npm pack --workspace ai-intervention-agent --dry-run --json` lists no path that contains `node_modules/`, `mocha` or `brace-expansion`.

Any other advisory on these packages fails the gate. The three advisories are fixed in the current lockfile, so the valve does not fire today.

The valve exists because a tree-wide `brace-expansion` 5.x override broke the 1.x consumers. `minimatch` 3.x inside the ESLint family calls the module directly, and 5.x exports named symbols only.

### Runtime exposure

None. Every affected copy lives in the `packages/vscode` dev toolchain (ESLint, Mocha, c8, the VS Code test runner). The Rust binary embeds no `node_modules`. The VSIX is built from an explicit file list with `vsce package --no-dependencies` (`scripts/package_vscode_vsix.mjs`), so no `node_modules` path can reach it.

## Rust crates

`cargo audit` checks `Cargo.lock` against the RustSec advisory database. It reads `.cargo/audit.toml`. Only a vulnerability fails it. A notice that is not a vulnerability (unmaintained, yanked) is printed and does not fail it.

The database changes every day, so a lock that was clean yesterday can fail today. RustSec published two vulnerabilities for `serde_json` 1.0.154 on 2026-12-06 (RUSTSEC-2026-0649 and RUSTSEC-2026-0650) while nothing in this repository had changed. `cargo update -p serde_json --precise 1.0.157` raised the crate to the patched version, and `cargo audit` passed again.

Three places run it:

- `make dependency-audit`, after the npm audit. The local recipe runs `cargo audit --no-yanked` for the advisory database, then `scripts/yanked_crates.py` for the yanked flag. Install cargo-audit first with `cargo install cargo-audit --locked`.
- The `build` job of `release.yml`, before anything is published. The job installs a fixed version of the tool (`cargo-audit@0.23.0`), and it calls `cargo-audit audit` directly, because `cargo audit` would first look for the toolchain of `rust-toolchain.toml`, which that job does not install. The tool also runs `cargo -V` in the repository, to name the index directory of its yanked check. The step sets `RUSTUP_TOOLCHAIN=stable`, so that this call does not make rustup download the pinned toolchain (in a container: 34 s with the download, 14 s without).
- `.github/workflows/rustsec-audit.yml`. It starts every day, when a pull request or a push to `main` changes `Cargo.lock`, `.cargo/audit.toml` or the workflow file itself, and on demand. It installs the same fixed version of the tool and runs the same command with the same `RUSTUP_TOOLCHAIN=stable`. A failed daily run tells the maintainer about a new vulnerability in a lock that nobody changed, before a release does. GitHub starts a scheduled run only from the default branch, and it disables the scheduled workflows of a public repository after 60 days with no activity in the repository. A workflow that was disabled has to be enabled again by hand. GitHub's documentation does not say whether a push or a pull request still starts a workflow in that state, and nobody has tried it here.

`test.yml` does not run it. Dependabot opens monthly update pull requests for the `cargo` ecosystem, and GitHub Dependency Review checks the dependencies that a pull request adds.

`.cargo/audit.toml` accepts two notices that were read: `chrono` (RUSTSEC-2026-0543, unmaintained) and `paste` (RUSTSEC-2024-0436, unmaintained). The file gives each one its reason and the event that brings it back. A new notice does not fail the job, but it prints. This repository keeps its logs free of warnings, so read the notice, then fix it or add it to the file with a reason.

The tool also asks the crates.io index whether each locked version is yanked. It asks for every crate at once and gives each request 10 seconds. On a slow or proxied network some requests run out of time, and the tool prints `error: couldn't check if the package is yanked: registry: request could not be completed in the allotted timeframe`, once for each one. The exit code stays 0, and the advisory check is complete, because it reads a local copy of the database. Only the yanked flag of those crates was not checked. A bare `cargo audit` on the machine of the maintainer still prints those lines. In a Linux container on the same machine the full tool answered every crate, and the output had no `error:` line. `cargo audit --no-yanked` skips the yanked check. `--no-fetch` does not skip it, but it changes it: the tool then asks nobody and reads the index files that cargo has cached for the registry that `~/.cargo/config.toml` names for crates.io. It prints `not found` (`No such crate in crates.io index` or `No such version in crates.io index`) for a crate or a version that those files do not hold, and the exit code stays 0. A version that was yanked after cargo last fetched its file does not show.

`make dependency-audit` does not use that burst. After `cargo audit --no-yanked`, `scripts/yanked_crates.py` reads the registry that cargo names for crates.io, at most 8 crates at a time, retries truncated or failed reads, and retries the failed names at 2 workers then 1 worker. It fails when a crate still cannot be read, a locked version is missing, or that version is yanked. A pass prints one line and no warning. The release workflow and the daily workflow still run the full `cargo-audit audit`.

## What the gate does not audit

### Python tools

The Python packages in `uv.lock` are development tools: `ruff`, `ty`, `pytest` and their plugins. They ship to nobody, because the Rust binary replaces the Python package. The gate does not audit them.

## Checks to run after a change

```bash
npm audit --audit-level=moderate --json
npm ls glob minimatch semver
gh api /advisories/<GHSA-id>
uv run python scripts/dependency_audit.py --gate pr
```

`npm ls` lists nothing until `npm ci` has installed the packages. `gh` needs a login.

On macOS, when a bare `cargo audit` (full yanked check) prints `error: couldn't check if the package is yanked:` timeout lines but exits 0, prefer `make dependency-audit` for Rust lockfile coverage: it runs `cargo audit --no-yanked` plus `scripts/yanked_crates.py`, which is the fail-closed local gate. Those bare timeout lines are the documented F2 residual (cargo-audit 0.23.0 parallel 10 s lookups against a slow or mirrored crates.io path); they are not a gate failure while `make dependency-audit` passes. Authoritative full yanked coverage remains `make dependency-audit` locally and `cargo-audit audit` on Linux CI/release.
