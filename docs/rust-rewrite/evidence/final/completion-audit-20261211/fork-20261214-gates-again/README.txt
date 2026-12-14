Remaining gates after the browser suite rerun, on the clean worktree of 745fa13f.
PATH included ~/.cargo/bin. CARGO_TARGET_DIR was unset.
DYLD_LIBRARY_PATH included the 1.100.1 toolchain lib directory.
The binary hash stayed 3e03cc3a9b67d82ef5f6aa4c00051df2bd9952a0d6c8865d417e16e258ffd6ba.
That is the binary the browser rerun used. The worktree stayed clean.

gates.txt
    make pre-commit: exit 0.
    cargo xtask e2e: exit 0. 13 pass, 0 fail, 0 skip.
    cargo xtask contract mcp-verify --slow: exit 0. 122 scenarios, 122 pass.
    npm ci: exit 0. found 0 vulnerabilities.
    make vscode-check: exit 0. 202 passing, 2 pending.
    The VSIX is 2.94 MB. BUILD_ID is 745fa13f. extension/strip-markdown.js is 3193 bytes.
    npm run vscode:lint: exit 0.
    AIIA_REAL_TERMINAL_NOTIFIER=1 npm run vscode:test: exit 0. 204 passing.
    actionlint: exit 0. The command printed nothing.
    make dependency-audit: exit 0. 1645 advisories. yanked checker 445 packages, 0 yanked.
    The log has no line that starts with warning: or error:.

The review of 622211b9 is recorded here.
diff-comb --commit 622211b9: coverage 4/4, no findings, exit 0, receipt 20261214T201402Z-e63ef59b.
