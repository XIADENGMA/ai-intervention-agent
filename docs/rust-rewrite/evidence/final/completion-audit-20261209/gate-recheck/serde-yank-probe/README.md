# Serde yank bump probe (isolated worktree)

Ran on a throwaway branch/worktree from `c3734170`, then removed. The frozen `rust-rewrite` tip was not changed.

## What changed in the probe

- `serde` / `serde_core` / `serde_derive`: `1.0.229` → `1.0.230` (12 lines in `Cargo.lock`)
- Page brotli total: `418803` → `419636` (+833), still under `430000`
- the page script and `app_bg.wasm` hashes changed; `boot.js` unchanged
- `cargo audit --no-yanked`: still exit 0 with no vulnerability listing
- Full `cargo audit`: yanked-timeout `error:` lines from the network path may still appear; check `audit-full.txt` for whether the three serde yanked **warnings** are gone

## Note on audit logs

`audit-full.txt` / `audit-no-yanked.txt` were truncated when the throwaway worktree was removed mid-capture. Prefer the size-gate numbers and wasm hash compare as the hard evidence from this probe. Re-run audits on `rust-rewrite` after an authorized bump.

## Files

- `report.txt` — update + wasm compare
- `size-gate.txt` — size-gate after rebuild
- `audit-no-yanked.txt` / `audit-full.txt`
- `Cargo.lock.diffstat.txt` / `Cargo.lock.diff.head.txt`

## Next step when authorized

Follow `../../serde-yank-bump-playbook.md` on `rust-rewrite` itself and keep the regenerated wasm assets in the same commit if they change.
