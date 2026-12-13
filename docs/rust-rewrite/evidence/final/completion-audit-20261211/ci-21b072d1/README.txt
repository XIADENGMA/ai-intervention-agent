make ci on the clean worktree of 21b072d1, 2026-12-13.

Worktree: /Users/xiadengma/Downloads/arch/aiia-accept-21b072d1
CARGO_TARGET_DIR: /Users/xiadengma/Downloads/arch/aiia-accept-84314002/target
Log: make-ci.txt

Exit 0. The worktree stayed clean.
pytest: 6679 passed, 18 skipped, 1344 subtests.
Workspace tests: 413 test result: ok lines, 0 FAILED.
contract verify: 285 pass. mcp-verify: 118 pass.
size-gate brotli: 423854, budget 430000.
lottie-scan: 7 files, 0 failed.
The only lines that contain error: are test names. No diagnostic
warning: or error: line.
ruff, ty, the i18n checks, minify, precompress, PWA icons, version
check, and the red-team i18n runtime all passed.
