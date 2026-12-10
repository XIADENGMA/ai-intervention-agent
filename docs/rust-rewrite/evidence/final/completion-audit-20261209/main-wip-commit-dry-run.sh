#!/usr/bin/env bash
# Dry-run helper for committing the 83-path main WIP.
# Does NOT modify git state. Run only as a preview.
set -euo pipefail
MAIN="${1:-/Users/xiadengma/Downloads/arch/ai-intervention-agent}"
cd "$MAIN"
echo "worktree: $MAIN"
echo "branch: $(git rev-parse --abbrev-ref HEAD)"
echo "tip: $(git rev-parse --short HEAD)"
echo "dirty paths: $(git status --porcelain | wc -l | tr -d ' ')"
echo
echo "This script only prints a suggested add order. It does not git add or commit."
echo "Authorize explicitly before any real commit."
echo
echo "See main-wip-commit-slices.md for group membership."
echo "Suggested five commits:"
echo "  1) Lottie assets + optimize_lottie.py"
echo "  2) empty-state draw JS/CSS/webview + r1124 tests"
echo "  3) permission bar + r1126 tests/locales"
echo "  4) stripMarkdown + r1127 tests"
echo "  5) docs/changelog/tooling leftovers"
echo
git status -sb | head -n 5
