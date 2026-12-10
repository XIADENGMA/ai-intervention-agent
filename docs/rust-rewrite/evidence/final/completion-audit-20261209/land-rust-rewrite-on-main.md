# How to land `rust-rewrite` on `main`

Docs only. Do not run the destructive steps without an explicit non-away authorize.

## Facts (verified)

| Fact | Value |
| --- | --- |
| `main` tip | `084c664f` |
| `rust-rewrite` tip | run `git rev-parse --short rust-rewrite` |
| Merge-base | `084c664f` (= `main` tip) |
| Ancestry | `main` **is an ancestor of** `rust-rewrite` |
| Commits on `main` not in `rust-rewrite` | **0** |
| Commits on `rust-rewrite` not in `main` | ~1335 (Rust cutover + docs + serde bump) |
| Local `main` worktree | **83 dirty paths** (R1124–R1127 WIP) |
| Fast-forward possible? | **Yes**, once the `main` worktree is clean |

## What “update main to rust” means here

Because `main` is already behind on the same line of history, landing is a **fast-forward** of the `main` branch pointer to `rust-rewrite` (or a PR that fast-forwards). It is not a conflicted three-way merge of divergent commits.

## Blocker

The live `main` worktree still has uncommitted Python/JS WIP. Fast-forward or checkout will refuse or risk losing that work. Those changes also do **not** apply as-is onto the Rust/WASM tree; they need a port after they are committed (or after you deliberately drop them).

## Recommended sequence

1. **Commit the 83-path WIP on `main`** (see `main-wip-commit-slices.md`). Do not push yet unless asked.
2. **Port R1124–R1127 into Rust** on top of current `rust-rewrite` (sketches and asset backups already under this folder / `docs/rust-rewrite/wip-main/`).
3. **Fast-forward `main`** to the ported tip:

```bash
# only after main worktree is clean and you authorize
git -C /Users/xiadengma/Downloads/arch/ai-intervention-agent fetch . rust-rewrite:rust-rewrite
git -C /Users/xiadengma/Downloads/arch/ai-intervention-agent merge --ff-only rust-rewrite
```

Or push `rust-rewrite` and open a PR into `main` for the same fast-forward.

## Faster path (higher product risk)

If you authorize skipping the port for now:

1. Stash, commit-aside, or discard the 83 WIP (explicit choice).
2. Fast-forward `main` → `rust-rewrite`.
3. Re-implement R1124–R1127 later on Rust.

Empty-state Lottie JSON already scanned as **supported** by the Rust player (`gate-recheck/lottie-scan-wip-backup.txt`), so the asset half of R1125 is low risk once authorized to copy into the product tree.

## Hard stops still in force until authorize

- Do not commit the `main` worktree from an away auto-reply alone.
- Do not fast-forward `main`.
- Do not push / tag / release.
