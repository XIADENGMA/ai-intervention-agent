F2 recheck, 2026-12-13. Lock: current Cargo.lock on 00f1f85b. Product files did not change after 1ae889ae; git diff --stat 1ae889ae..HEAD lists only the four evidence markdown files.

mac-cargo-audit.txt
    cargo audit in the product checkout. Exit 0. 33 lines of
    "couldn't check if the package is yanked". 1641 advisories, 455 crate dependencies.

mac-cargo-audit-official-index.txt
    Same tool, run from /tmp so the home cargo config does not replace crates.io.
    The index directory is index.crates.io. Exit 0. 276 yanked-check timeout lines.
    Switching this Mac off the USTC mirror does not clear the log.

mac-cargo-audit-limited-proxy.txt
    Same tool, index replaced with a local proxy that forwards to the USTC mirror
    with 8 requests in flight. Exit 0. 77 timeout lines. The proxy recorded 395
    hits and 0 upstream failures. cargo-audit starts the crate requests together
    and gives each one 10 seconds, including time spent waiting for the proxy.

mac-cargo-audit-no-fetch.txt
    cargo audit --no-fetch in the product checkout. Exit 0. No error or warning
    line. This reads the local index cache and does not refresh it.

linux-cargo-audit.txt
    cargo-audit 0.23.0 audit inside rust:1.100.1-bookworm, current lock mounted
    read-only. Exit 0. 1641 advisories, 455 crate dependencies. No error,
    warning, or yanked line.

yanked-control-live.txt
    A one-crate lock for serde 1.0.229, which the official index marks yanked.
    cargo audit --deny yanked exits 1 and names the yanked crate.

yanked-control-cached.txt
    The same lock after that live fetch, cargo audit --no-fetch --deny yanked.
    Exit 1. The cached check still reports the yanked version.

yanked-control-empty-cache.txt
    The same lock with an empty cache and --no-fetch. The log prints
    "couldn't check if the package is yanked" and the process still exits 0.
    A zero exit from --no-fetch is not a yanked proof unless the log has no
    such line.

The Makefile and the release workflow still run the full cargo audit. This
recheck does not change that gate. The live yanked proof for this lock is the
Linux container log.
