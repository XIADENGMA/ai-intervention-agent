Rerun on the clean worktree of 745fa13f after ~/.cargo/bin/cargo became
huacnlee/cargo 0.103.0-2. cargo -V printed cargo 1.102.0. cargo.rustup -V
still printed cargo 1.100.1. The earlier green runs used that rustup cargo.

Worktree: /Users/xiadengma/Downloads/arch/aiia-accept-745fa13f
The worktree stayed clean.

The fork ignores CARGO_TARGET_DIR and prints a warning when that variable
is set. The first make ci, with CARGO_TARGET_DIR set, failed one pytest:
the probe doctest log contained that warning. A later make ci without
CARGO_TARGET_DIR exited 0 and still printed
warning: stripping debug info with rust-objcopy failed.
rust-objcopy cannot load libLLVM.dylib from the path it searches.
The file is in the toolchain lib directory. Setting DYLD_LIBRARY_PATH to
that directory, then rebuilding the host crate, made rust-objcopy run.
The stored make ci used that library path and did not set CARGO_TARGET_DIR.
CARGO_FORK_AUTO_UPDATE was 0 for that run.

make-ci.txt
    Exit 0. pytest 6679 passed, 18 skipped, 1344 subtests.
    Workspace tests: 413 test result: ok lines, 0 FAILED.
    contract verify: 285 pass. mcp-verify: 118 pass.
    size-gate brotli: 423400, budget 430000. Page version aa315d1686de.
    lottie-scan: 7 files, 0 failed.
    The log has no diagnostic line that starts with warning: or error:.
    Five lines contain the substring error: inside passing test names
    in mcp::pyerror and service::error. Those lines end in ok.

gates.txt
    make pre-commit, cargo xtask e2e, cargo xtask contract mcp-verify --slow,
    npm ci, make vscode-check, npm run vscode:lint,
    AIIA_REAL_TERMINAL_NOTIFIER=1 npm run vscode:test, and actionlint.
    Every step exited 0. The log has no warning: or error: line.
    e2e: 13 pass, 0 fail, 0 skip.
    mcp-verify --slow: 122 pass, 0 pending, 0 fail.
    vscode-check: 202 passing, 2 pending. The real-notifier run printed
    204 passing. BUILD_ID 745fa13f. extension/strip-markdown.js 3193 bytes.
    Two trailing spaces in the VSIX file list were removed.

dependency-audit.txt
    The first gate runs after the fork install failed. The yanked checker
    could not read some crate records: SSL unexpected EOF from the USTC
    mirror. One standalone checker run passed, and later full gates failed
    again. After the browser suite, make dependency-audit exited 0.
    yanked-crates: 445 crates.io packages, 0 yanked. No warning: or error: line.

run-all.txt
    tools/browser/run-all.sh --work /private/tmp/aiia-browser-runs-20261214-fork
    Oracle: /private/tmp/aiia-oracle-final
    Oracle Python: the main checkout .venv.
    CARGO_TARGET_DIR was unset, so the suite used ./target/debug/ai-intervention-agent.
    Exit 0. 34 script-engine rows. Each score is full. No script was skipped.
    The score lines match browser-20261214/run-all.txt.
    Every K-02 line that opened a Rust page reports 0 unallowed errors,
    warnings, and page errors.
