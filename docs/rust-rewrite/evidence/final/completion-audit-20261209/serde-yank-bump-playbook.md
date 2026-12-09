# Playbook: bump yanked serde 1.0.229 → 1.0.230

Do **not** run this until the owner authorizes a post-sign-off `Cargo.lock` change.

## Why

Full `cargo audit` (as in `make dependency-audit`) reports allowed warnings that `serde`, `serde_core`, and `serde_derive` 1.0.229 are yanked. `cargo audit --no-yanked` stays clean for vulnerabilities. The user’s “no warning/error lines” rule makes the yanked warnings worth clearing when authorized.

## Dry-run already observed

```bash
cargo update -p serde -p serde_core -p serde_derive --dry-run
# Updating serde v1.0.229 -> v1.0.230
# Updating serde_core v1.0.229 -> v1.0.230
# Updating serde_derive v1.0.229 -> v1.0.230
```

## Steps after authorize

```bash
export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$HOME/.local/share/fnm/aliases/default/bin:/opt/homebrew/bin:$PATH"
cargo update -p serde -p serde_core -p serde_derive
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo xtask build-ui
cargo xtask size-gate
cargo test -p ai-intervention-agent --lib
RUSTUP_TOOLCHAIN=stable cargo audit --no-yanked
# Prefer also: make dependency-audit  (expects npm on PATH; yanked-timeout error lines may still appear on this Mac)
```

Record before/after page brotli totals and whether `assets/wasm` hashes changed. Commit the lock (and any regenerated wasm assets if they change) with a message that names the yanked fix.

## Out of scope unless asked

- Committing the 83-path `main` WIP
- Porting R1124–R1127
- Ignoring yanked crates in `.cargo/audit.toml` (that hides the signal; prefer the version bump)

## Measured probe (docs only, not applied)

Isolated worktree from `c3734170` (`gate-recheck/serde-yank-probe/`):

- Lock-only change of the three crates to `1.0.230`
- Brotli total rose by 833 bytes to `419636` (still under budget)
- the page script / `app_bg.wasm` changed; `boot.js` did not
