# Dependency audit notes (host recheck)

## npm

With `fnm`’s `npm` on `PATH`, `make dependency-audit`’s Python gate passes: no unaccepted npm findings.

## cargo audit (full, as `make dependency-audit` runs it)

Exit code was 0, but the log is **not** clean under the user’s “no warning/error lines” rule:

1. Many `error: couldn't check if the package is yanked` lines from crates.io timeouts behind this Mac’s network path. Same class of noise recorded in earlier final evidence; the Mac host gate preferred `cargo audit --no-yanked` for that reason.
2. Three **allowed warnings**: `serde`, `serde_core`, and `serde_derive` at `1.0.229` are yanked on the registry.

## cargo audit --no-yanked

Already recorded in `cargo-audit-no-yanked.txt`: exit 0, 452 crates scanned, no vulnerabilities printed. That is the clean vulnerability proof on this host.

## Proposed lock fix (not applied)

`cargo update -p serde -p serde_core -p serde_derive --dry-run` would move those three crates to `1.0.230`. That changes `Cargo.lock` (product freeze boundary). It may change the wasm page / release binary hashes, so it needs an explicit owner go-ahead after sign-off, then a rebuild + size-gate + focused tests.

## Windows clippy environment

First attempt failed: no `x86_64-w64-mingw32-gcc`. Installed Homebrew `mingw-w64`. Retry in `windows-clippy.txt` exits 0 with no `warning:` / `error:` lines.
