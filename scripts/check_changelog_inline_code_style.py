#!/usr/bin/env python3
r"""检查 ``CHANGELOG.md`` 里围栏代码块之外有没有双反引号写法的行内代码。

Markdown 行内代码用单反引号（`` `X` ``）。围栏 `` ``` `` 之外，``X`` 里不含反引号的
双反引号写法（reStructuredText 风格）会被报错。``X`` 本身含字面单反引号时，
双反引号是合法写法，不会被报。

用法::

    python scripts/check_changelog_inline_code_style.py        # 检查
    python scripts/check_changelog_inline_code_style.py --fix  # 原地修复

退出码：``0`` 通过（或 ``--fix`` 后没有违规）；``1`` 发现违规，打印行号、匹配内容和
建议写法。

围栏内的内容一律跳过。脚本只用标准库，让 pre-commit 冷启动尽量快。
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

INLINE_DOUBLE_BACKTICK_RE = re.compile(r"(?<!`)``([^`]+)``(?!`)")


FENCE_RE = re.compile(r"^\s*```")


def find_violations(text: str) -> list[tuple[int, str, str]]:
    """扫 CHANGELOG 文本，返回违规列表。"""
    violations: list[tuple[int, str, str]] = []
    in_fence = False

    for idx, line in enumerate(text.splitlines(), start=1):
        if FENCE_RE.match(line):
            in_fence = not in_fence
            continue
        if in_fence:
            continue

        for match in INLINE_DOUBLE_BACKTICK_RE.finditer(line):
            full = match.group(0)
            inner = match.group(1)
            suggested = f"`{inner}`"
            violations.append((idx, full, suggested))

    return violations


def fix_text(text: str) -> str:
    """fence-aware 替换 ``X`` → `X`。"""
    lines = text.splitlines(keepends=True)
    in_fence = False
    out_lines: list[str] = []
    for line in lines:
        if FENCE_RE.match(line):
            in_fence = not in_fence
            out_lines.append(line)
            continue
        if in_fence:
            out_lines.append(line)
            continue
        out_lines.append(INLINE_DOUBLE_BACKTICK_RE.sub(r"`\1`", line))
    return "".join(out_lines)


def main() -> int:
    parser = argparse.ArgumentParser(
        description=(
            "Lint CHANGELOG.md for double-backtick inline code outside "
            "fenced blocks. Suggest single-backtick form."
        )
    )
    parser.add_argument(
        "path",
        nargs="?",
        default="CHANGELOG.md",
        help="path to CHANGELOG.md (default: CHANGELOG.md in CWD)",
    )
    parser.add_argument(
        "--fix",
        action="store_true",
        help="auto-fix in place (fence-aware, idempotent)",
    )
    args = parser.parse_args()

    path = Path(args.path)
    if not path.exists():
        print(f"❌ file not found: {path}", file=sys.stderr)
        return 1

    text = path.read_text(encoding="utf-8")

    if args.fix:
        fixed = fix_text(text)
        if fixed == text:
            print("✅ no changes: CHANGELOG inline-code already conforms.")
            return 0
        path.write_text(fixed, encoding="utf-8")
        print(f"✅ fixed in place: {path}")
        return 0

    violations = find_violations(text)
    if not violations:
        print(
            "✅ CHANGELOG inline-code style OK (no double-backtick code outside fenced blocks)."
        )
        return 0

    print(
        f"❌ {len(violations)} double-backtick inline-code violation(s) in {path}:",
        file=sys.stderr,
    )
    print(
        "    Use single-backtick `X` for inline code outside fenced blocks, "
        "not reStructuredText-style ``X``.",
        file=sys.stderr,
    )
    print(file=sys.stderr)
    for line_num, full, suggested in violations[:20]:
        print(
            f"  CHANGELOG.md:{line_num}: {full!r} → suggest {suggested!r}",
            file=sys.stderr,
        )
    if len(violations) > 20:
        print(
            f"  ... and {len(violations) - 20} more.",
            file=sys.stderr,
        )
    print(file=sys.stderr)
    print(
        "Auto-fix: run `python scripts/check_changelog_inline_code_style.py --fix`",
        file=sys.stderr,
    )
    return 1


if __name__ == "__main__":
    sys.exit(main())
