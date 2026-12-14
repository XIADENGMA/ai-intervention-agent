Later rerun on the same clean worktree of 745fa13f.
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
    size-gate brotli: 423400, budget 430000. Page version aa315d1686de.
    lottie-scan: 7 files, 0 failed.
    The log has no diagnostic line that starts with warning: or error:.
    Five lines contain the substring error: inside passing test names.

pytest-rs.txt
    The same pytest command, with -rs, exited 0.
    6695 passed, 2 skipped, 1344 subtests.
    SKIPPED tests/test_script_output_has_no_dash_or_rst_backticks.py: its messages talk about double backticks.
    SKIPPED tests/test_feat_audit_todo_status_r286.py: TODO.md does not exist.
    The stored make ci in fork-20261214 printed 6679 passed and 18 skipped.
    That log file was written at 12:32. Root node_modules on this worktree
    was dated 13:04 before this rerun. The later vscode-check had already
    written packages/vscode/ai-intervention-agent-1.9.2.vsix.
    Tests that skip without root ESLint, acorn, the TypeScript compiler, or a
    vsix are the extra skips in that earlier count. This rerun executed them.

gates.txt
    make pre-commit, cargo xtask e2e, cargo xtask contract mcp-verify --slow,
    npm ci, make vscode-check, npm run vscode:lint,
    AIIA_REAL_TERMINAL_NOTIFIER=1 npm run vscode:test, actionlint, and
    make dependency-audit. Every step exited 0.
    e2e: 13 pass, 0 fail, 0 skip.
    mcp-verify --slow: 122 pass, 0 pending, 0 fail.
    vscode-check: 202 passing, 2 pending.
    The real-notifier run printed 204 passing.
    BUILD_ID 745fa13f. extension/strip-markdown.js 3193 bytes.
    actionlint printed nothing.
    yanked-crates: 445 crates.io packages, 0 yanked.
    The log has no warning: or error: line.
    The first pre-commit attempt exited 2 because cargo was not on PATH.
    That attempt is not this log. The rerun put ~/.cargo/bin on PATH.

run-all.txt
    tools/browser/run-all.sh --work /private/tmp/aiia-browser-runs-20261214-fork-recheck
    Oracle: /private/tmp/aiia-oracle-final
    Oracle Python: the main checkout .venv.
    CARGO_TARGET_DIR was unset.
    Exit 0. 34 script-engine rows. Each score is full. No script was skipped.
    The score lines match fork-20261214/run-all.txt.
    Every K-02 line that opened a Rust page reports 0 unallowed errors,
    warnings, and page errors.
