Later check on the clean worktree of 745fa13f.
cargo -V printed cargo 1.102.0 (huacnlee/cargo 0.103.0-2).
cargo-audit is 0.23.0. crates.io still lists 0.23.0 as the newest release.
The advisory database commit is 2aa72f01.

dependency-audit.txt
    make dependency-audit exited 0.
    cargo audit --no-yanked loaded 1643 security advisories.
    It scanned 455 crate dependencies.
    yanked-crates: 445 crates.io packages, 0 yanked.
    The log has no warning: or error: line.
    The earlier passing log loaded 1641 advisories.
    The new advisories are RUSTSEC-2026-0672 for oxml,
    RUSTSEC-2026-0673 for slack-morphism, and RUSTSEC-2026-0674 for uu_split.
    Cargo.lock does not contain those three crate names.

bare-cargo-audit.txt
    A bare cargo audit exited 0.
    It printed 28 error lines. Each one says the yanked check
    could not finish in the allotted timeframe.
    This is the same local limit recorded as F2.
    make dependency-audit does not run that burst.
    The release workflow still runs the full cargo-audit audit.
