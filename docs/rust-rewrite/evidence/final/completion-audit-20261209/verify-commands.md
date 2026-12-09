# Commands that prove the verification still holds

Run these from the rust-rewrite worktree. None of them edit `main`.

## Tree and main guard

```bash
git status --short --branch
git rev-parse --short HEAD
./tools/check-main-untouched.sh
```

Expect: clean `rust-rewrite` branch, and five `ok` lines from the guard (`main` still `084c664f`, 83 WIP paths, packed text patch and untracked copies match).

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

## Read first on return

1. `RETURN-BRIEF.md`
2. `owner-decisions-status.md`
3. `main-wip-commit-plan.md` (only if you authorize committing the WIP)
4. `port-checklist-main-wip.md` (only after that commit exists)
