#!/usr/bin/env python3
"""Keep ``packages/vscode/strip-markdown.js`` in lockstep with the Web UI oracle.

The page ships ``crates/aiia-ui/src/notifications/strip_markdown.inc.js`` (ESM).
The VS Code host needs the same algorithm as CommonJS, and the VS Code panel loads
the same file as a classic script, possibly twice (see ``OPEN`` below). This script
builds that file from the oracle and either writes it or fails in ``--check`` mode.

Usage::

    uv run --frozen python scripts/sync_vscode_strip_markdown.py --check
    uv run --frozen python scripts/sync_vscode_strip_markdown.py --write
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
INC_JS = (
    REPO_ROOT / "crates" / "aiia-ui" / "src" / "notifications" / "strip_markdown.inc.js"
)
SHARED_JS = REPO_ROOT / "packages" / "vscode" / "strip-markdown.js"

HEADER = (
    "/** Shared NotificationManager.stripMarkdown for VS Code host + panel "
    "notify paths (R1127).\n"
    " * Generated from crates/aiia-ui/src/notifications/strip_markdown.inc.js "
    "by scripts/sync_vscode_strip_markdown.py — do not edit by hand.\n"
    " */\n"
)

FOOTER = """
if (typeof module !== 'undefined' && module.exports) {
  module.exports = { stripMarkdown }
}
if (typeof globalThis !== 'undefined') {
  globalThis.AIIA_stripMarkdown = stripMarkdown
}
"""

# The panel loads this file with a <script> tag, and loads it again by hand when a task arrives before that tag has
# run (the lazy loader of webview-ui.js asks only whether ``AIIA_stripMarkdown`` exists). A classic script that
# declares a top-level ``const`` cannot run twice in one page: the second run stops with "Identifier
# 'NOTIFICATION_MARKDOWN_FENCE' has already been declared", the page's error handler shows that as a fatal error
# and hides the task tabs. So every name of the file lives inside a function, and a second run only sets
# ``AIIA_stripMarkdown`` again.
OPEN = ";(function () {\n"
CLOSE = "})()\n"


def render(inc_text: str) -> str:
    body = inc_text.replace("export function stripMarkdown", "function stripMarkdown")
    if not body.endswith("\n"):
        body += "\n"
    return HEADER + OPEN + body + FOOTER + CLOSE


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument(
        "--check",
        action="store_true",
        help="exit 1 when packages/vscode/strip-markdown.js is stale",
    )
    mode.add_argument(
        "--write",
        action="store_true",
        help="rewrite packages/vscode/strip-markdown.js from the oracle",
    )
    args = parser.parse_args(argv)

    if not INC_JS.is_file():
        print(f"missing oracle: {INC_JS}", file=sys.stderr)
        return 2

    expected = render(INC_JS.read_text(encoding="utf-8"))
    current = SHARED_JS.read_text(encoding="utf-8") if SHARED_JS.is_file() else None

    if args.check:
        if current == expected:
            print(f"OK: {SHARED_JS.relative_to(REPO_ROOT)} matches the Web UI oracle")
            return 0
        print(
            f"STALE: {SHARED_JS.relative_to(REPO_ROOT)} differs from "
            f"{INC_JS.relative_to(REPO_ROOT)}\n"
            "Run: uv run --frozen python scripts/sync_vscode_strip_markdown.py --write",
            file=sys.stderr,
        )
        return 1

    SHARED_JS.parent.mkdir(parents=True, exist_ok=True)
    SHARED_JS.write_text(expected, encoding="utf-8")
    print(f"wrote {SHARED_JS.relative_to(REPO_ROOT)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
