Dependency audit after the browser suite rerun, on the clean worktree of 745fa13f.
cargo-audit is 0.23.0.
crates.io lists 0.23.0 as the newest version. The crate page was updated 2026-11-10.
cargo search --registry crates-io also printed cargo-audit = "0.23.0".

dependency-audit.txt
    make dependency-audit exited 0.
    npm audit had no unaccepted findings.
    cargo audit --no-yanked loaded 1645 advisories and scanned 455 crate dependencies.
    The previous recorded count was 1643.
    The new advisories include RUSTSEC-2026-0675 for ecdsa and RUSTSEC-2026-0676 for s2n-quic.
    Cargo.lock does not contain ecdsa or s2n-quic.
    The earlier new names, oxml, slack-morphism, and uu_split, are also absent from the lock.
    yanked checker: 445 crates.io packages, 0 yanked.
    The log has no line that starts with warning: or error:.
    The worktree stayed clean.

bare-cargo-audit.txt
    Bare cargo audit exited 0.
    It loaded 1645 advisories and scanned 455 crate dependencies.
    It printed 28 yanked timeout error lines.
    F2 stays open.
    Yanked checks stay enabled.

The review of 0abd2b42 is recorded here.
diff-comb --commit 0abd2b42: coverage 5/5, no findings, exit 0, receipt 20261214T190604Z-62274fd6.
