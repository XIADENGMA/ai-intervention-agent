Remaining acceptance gates on 761aa8f8, 2026-12-13.

The clean worktree was /Users/xiadengma/Downloads/arch/aiia-accept-761aa8f8 at 761aa8f8. That commit differs from bdfa0f9c only in the four evidence markdown files. The worktree stayed clean.

gates.txt
    make dependency-audit, make pre-commit, cargo xtask e2e,
    cargo xtask contract mcp-verify --slow, npm ci, make vscode-check,
    npm run vscode:lint, AIIA_REAL_TERMINAL_NOTIFIER=1 npm run vscode:test,
    and actionlint on the workflow files. Every step exited 0.
    dependency-audit: npm audit passed; cargo audit --no-yanked loaded
    1641 advisories and scanned 455 crate dependencies; yanked-crates
    passed 445 crates.io packages, 0 yanked. The log has no warning: or
    error: line.
    e2e: 13 pass, 0 fail, 0 skip.
    mcp-verify --slow: 122 pass, 0 pending, 0 fail.
    npm ci: 204 packages, 0 vulnerabilities.
    vscode-check: 202 passing, 2 pending. The two pending cases are the
    bundled-binary escape checks. VSIX 2.94 MB, BUILD_ID 761aa8f8,
    extension/strip-markdown.js 3193 bytes.
    real-notifier vscode test: 204 passing, 0 pending.
    vscode lint and actionlint exited 0. actionlint printed nothing.

make-ci-bdfa0f9c.txt
    Full make ci log from the clean worktree of bdfa0f9c. pytest 6679
    passed, 18 skipped, 1344 subtests. 413 test result: ok lines, 0 FAILED.
    contract 285 and mcp 118. size-gate brotli 423854. lottie-scan 7 files,
    0 failed. The only lines that contain error: are test names.

make-ci-bdfa0f9c-facts.txt
    The counts taken from that log. The later evidence commit did not
    change product files, so this make ci was not rerun on 761aa8f8.
    The remaining gates above were rerun on 761aa8f8.
