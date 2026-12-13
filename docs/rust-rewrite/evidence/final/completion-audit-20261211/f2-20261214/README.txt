Linux cargo-audit rerun, 2026-12-14. Lock: current Cargo.lock.
Image: rust:1.100.1-bookworm. cargo-audit 0.23.0.
The worktree was mounted read-only. CARGO_HOME was the cached Linux
cargo home from the earlier run.

linux-cargo-audit.txt
    RUSTUP_TOOLCHAIN=1.100.1, the toolchain already in the image.
    cargo -V succeeded. cargo-audit audit exited 0.
    Loaded 1641 advisories. Scanned 455 crate dependencies.
    No warning, error, or yanked line.

linux-cargo-audit-no-toolchain.txt
    Same audit without RUSTUP_TOOLCHAIN. rustup tried to download the
    toolchain named by rust-toolchain.toml and the TLS download failed.
    cargo -V then failed. cargo-audit still exited 0, and it printed
    "warning: couldn't update crates.io index". That run is not the
    yanked proof. The pinned-toolchain log is.
