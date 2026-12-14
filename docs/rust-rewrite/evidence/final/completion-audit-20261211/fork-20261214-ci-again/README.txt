Another make ci on the clean worktree of 745fa13f.
cargo -V printed cargo 1.102.0 (huacnlee/cargo 0.103.0-2).
PATH included ~/.cargo/bin. CARGO_TARGET_DIR was unset.
CARGO_FORK_AUTO_UPDATE was 0.
DYLD_LIBRARY_PATH included the 1.100.1 toolchain lib directory.
The worktree stayed clean.

make-ci.txt
    The make ci command exited 0.
    pytest: 6695 passed, 2 skipped, 1344 subtests.
    Workspace tests: 413 test result: ok lines, 0 FAILED.
    contract verify: 285 pass. mcp-verify: 118 pass.
    size-gate brotli: 423400. Page version aa315d1686de.
    lottie-scan: 7 files, 0 failed.
    The log has no diagnostic line that starts with warning: or error:.
    Five lines contain the substring error: inside passing test names.

dirty-lock-tests.txt
    The rust-rewrite checkout still has an uncommitted uv.lock.
    That file names mirrors.aliyun.com.
    pytest of the two public-lock test files exited 1.
    4 failed, 24 passed.
    The failures are the public-host checks and the selector that runs them.
    The clean worktree uses the committed public lock.
    The dirty file stays uncommitted.
