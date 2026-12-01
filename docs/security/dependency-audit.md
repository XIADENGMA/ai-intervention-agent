# Dependency security audit

`scripts/dependency_audit.py` is the one entry point for dependency security checks on a developer machine, in a pull request, and at release time.

```bash
uv run python scripts/dependency_audit.py --gate local
uv run python scripts/dependency_audit.py --gate pr
uv run python scripts/dependency_audit.py --gate release
```

`make dependency-audit` runs the local form.

## Gate levels

| Context | Command | Result |
| --- | --- | --- |
| Local development | `--gate local` | Fails on Python vulnerabilities and on npm findings that are not accepted. Accepted npm dev-tool findings print a warning. |
| Pull request | `--gate pr`, plus GitHub Dependency Review | Fails on findings that are not accepted. Dependency Review also blocks new moderate-or-higher vulnerable dependencies that the PR adds. |
| Release | `--gate release` | Fails on Python vulnerabilities and on npm findings that are not accepted, before any artifact is published. Accepted npm dev-tool findings must stay documented here and must not appear in the VS Code package dry-run. |

The three levels run the same checks. The `--gate` value only labels the output. When the script accepts an npm finding, every level prints a warning and checks the package dry-run.

## Python audit

The script exports the locked third-party requirements with all dependency groups and extras:

```bash
uv export --format requirements-txt --all-groups --all-extras --no-emit-project --no-hashes --frozen
```

`--frozen` reads `uv.lock` as committed. Without it, `uv export` locks again first: the audit would cover a lock that nobody committed.

It audits the exported file without resolving dependencies:

```bash
uvx pip-audit -r <exported-requirements> --format json --no-deps --disable-pip
```

Any `pip-audit` finding fails every gate level. The script leaves out the local editable project, because it is not a third-party dependency.

### Declared floors

The lock holds the versions the tests run on. It does not cover the oldest release that `pyproject.toml` allows. An install into an environment that already holds an older release keeps it, because `pip` does not upgrade a package that still satisfies the range. The script audits that set too:

```bash
uv pip compile pyproject.toml --resolution lowest-direct --no-header --no-annotate
uvx pip-audit -r <compiled-requirements> --format json --no-deps --disable-pip
```

`lowest-direct` takes the declared floor of every direct dependency and the newest release of everything else. A floor that admits a release with a published advisory fails every gate level.

To fix it, raise the floor to the first patched release, name the advisories in a comment next to the floor in `pyproject.toml`, and run `make lock`.

## npm audit

The script runs `npm audit --audit-level=moderate --json` against the root lockfile. The audit is clean today, and no finding is accepted.

The script has no exception for `@vscode/test-cli`, `diff`, or `serialize-javascript`. A new advisory on any of them fails the gate. `mocha` keeps only the exception for the `brace-expansion` chain, described under [The exception valve](#the-exception-valve). A `mocha` finding that comes through `diff` or `serialize-javascript` fails the gate.

### Overrides

The root `package.json` holds `overrides` that keep dev-toolchain packages at patched versions: `flatted`, `serialize-javascript`, `diff`, `glob` (`^14.0.6`) and `minimatch` (`^11.0.8`). `mocha`, `@vscode/test-cli`, `c8` (through `test-exclude`) and `eslint` ask for older majors, so `npm update` cannot move the nested copies.

The overrides are not exceptions. The audit stays clean with them, and the gate still fails when a new advisory reaches a package they do not cover.

After you raise an override floor, run `npm update <package> --package-lock-only`. With npm 12.2, `npm install --package-lock-only` kept the old locked copy when only the override changed. A test fails when a locked copy sits below its floor.

Remove the `glob` and `minimatch` overrides when one of these is true:

- Every consumer above asks for `glob >=14.0.6` and `minimatch >=11.0.8` itself.
- `npm audit` stops reporting `GHSA-3g3m-2fjr-6pw4` and `GHSA-qxr8-q827-836c` (`glob`) and `GHSA-g3hv-75wg-m249`, `GHSA-cf2h-pxjq-68xw`, `GHSA-c859-jr93-m5j4` and `GHSA-hqmv-qgp3-jx75` (`minimatch`) on the tree without overrides.

If a consumer breaks on `glob` 14 or `minimatch` 11, pin that consumer to a patched copy it supports. Otherwise, add an exception to the script and describe it on this page.

### The exception valve

The script keeps one narrow exception for the `brace-expansion` dev-toolchain chain: `brace-expansion`, `minimatch`, `glob`, `mocha`, `eslint`, `@eslint/config-array` and `@eslint/eslintrc`.

A finding on one of these packages is accepted only when both conditions hold:

- Every advisory it carries is `GHSA-3jxr-9vmj-r5cp`, `GHSA-mh99-v99m-4gvg` or `GHSA-rgw5-rvv9-x895`, or the finding is a transitive marker that points at the chain.
- `npm pack --workspace ai-intervention-agent --dry-run --json` lists no path that contains `node_modules/`, `mocha` or `brace-expansion`.

Any other advisory on these packages fails the gate. The three advisories are fixed in the current lockfile, so the valve does not fire today.

The valve exists because a tree-wide `brace-expansion` 5.x override broke the 1.x consumers. `minimatch` 3.x inside the ESLint family calls the module directly, and 5.x exports named symbols only.

### Runtime exposure

None. Every affected copy lives in the `packages/vscode` dev toolchain (ESLint, Mocha, c8, the VS Code test runner). The Python wheel ships no `node_modules`. The VSIX is built from an explicit file list with `vsce package --no-dependencies` (`scripts/package_vscode_vsix.mjs`), so no `node_modules` path can reach it.

## Checks to run after a change

```bash
npm audit --audit-level=moderate --json
npm ls glob minimatch
gh api /advisories/<GHSA-id>
uv run python scripts/dependency_audit.py --gate pr
```
