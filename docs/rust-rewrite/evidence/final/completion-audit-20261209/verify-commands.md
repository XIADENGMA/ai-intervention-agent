# Commands that prove the verification still holds

Run these from the rust-rewrite worktree. None of them edit `main`.

## Tree and main guard

```bash
git status --short --branch
git rev-parse --short HEAD
./tools/check-main-untouched.sh
```

Expect: clean `rust-rewrite` branch, and five `ok` lines from the guard (`main` still `084c664f`, 83 WIP paths, packed text patch and untracked copies match).

## PATH for this Mac

```bash
export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$HOME/.local/share/fnm/aliases/default/bin:/opt/homebrew/bin:$PATH"
```

Needed so `cargo` proxies, `uv`, and `npm` (for `make dependency-audit`) all resolve. Windows-gnu clippy also needs Homebrew `mingw-w64` (`x86_64-w64-mingw32-gcc`).

## Evidence guards

```bash
uv run --frozen pytest -q \
  tests/test_rewrite_audit_has_no_repeated_prose.py \
  tests/test_rust_rewrite_evidence_is_tracked.py
```

## Product delta since the signed-off code head

```bash
git diff --name-only d9ab5bc3 HEAD -- \
  crates src contract xtask Cargo.toml Cargo.lock rust-toolchain.toml \
  packaging tools/check-main-untouched.sh
```

Expect: empty (docs/evidence-only after the code head). If this prints files, stop and re-check before claiming the product is still frozen.

## Host gate quick set

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
RUSTUP_TOOLCHAIN=stable cargo audit --no-yanked
cargo xtask lottie-scan
cargo xtask size-gate
./tools/check-main-untouched.sh
```

See `gate-recheck/MATRIX.md` for the fuller recheck log set.

## Read first on return

1. `RETURN-BRIEF.md`
2. `INDEX.md`
3. `owner-decisions-status.md`
4. `serde-yank-bump-playbook.md` (only if authorizing the lock bump)
5. `main-wip-commit-plan.md` (only if authorizing the WIP commit)
6. `port-checklist-main-wip.md` (only after that commit exists)
