#!/usr/bin/env python3
"""检测指定 CSS 文件中「裸露」单引号字符串相对 baseline 的漂移。

项目自有 ``main.css`` 与 ``tri-state-panel.css`` 约定用双引号写属性选择器、
``font-family`` 等字符串。本脚本统计注释和 ``url(...)`` 块剔除后仍出现的
``'...'`` 字面量；超过 ``--baseline``（默认 ``DEFAULT_BASELINE``）则失败。

默认不扫 vendor ``prism.css`` 与 ``*.min.css``。计数低于 baseline 时通过并
提示下调 ``DEFAULT_BASELINE``。

用法::

    uv run python scripts/check_css_quote_consistency.py
    uv run python scripts/check_css_quote_consistency.py --baseline 5
    uv run python scripts/check_css_quote_consistency.py --quiet

退出码：``0`` 通过；``1`` 新增违规；``2`` 命令行参数错误（argparse 的退出码）。
目标文件不存在或读不了时，只在 stderr 打印 ``WARN`` 并跳过这个文件，不影响退出码。
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
DEFAULT_TARGETS: tuple[str, ...] = (
    "src/ai_intervention_agent/static/css/main.css",
    "src/ai_intervention_agent/static/css/tri-state-panel.css",
)
"""默认扫描的项目自有 CSS 路径（不含 vendor ``prism.css``）。"""

DEFAULT_BASELINE = 0
"""允许「裸露」单引号字符串的上限。"""


SINGLE_QUOTE_LITERAL_RE = re.compile(r"'[^']*?'")

URL_BLOCK_RE = re.compile(r"url\([^)]*\)", flags=re.DOTALL)

COMMENT_BLOCK_RE = re.compile(r"/\*[\s\S]*?\*/")


def _strip_comments_and_url_blocks(src: str) -> str:
    """删除 url(...) + /* ... */ 内容，避免误报合法嵌套引号场景。"""
    src = COMMENT_BLOCK_RE.sub("", src)
    src = URL_BLOCK_RE.sub("", src)
    return src


def count_naked_single_quotes(src: str) -> int:
    """返回 src 里"裸露"的 single-quote 字符串字面量个数。"""
    stripped = _strip_comments_and_url_blocks(src)
    return len(SINGLE_QUOTE_LITERAL_RE.findall(stripped))


def find_naked_single_quotes_with_lines(src: str) -> list[tuple[int, str]]:
    """返回 (line_number, literal) 列表，给违规 diagnostics 用。"""
    stripped = _strip_comments_and_url_blocks(src)
    out: list[tuple[int, str]] = []
    for m in SINGLE_QUOTE_LITERAL_RE.finditer(stripped):
        line_no = stripped[: m.start()].count("\n") + 1
        out.append((line_no, m.group(0)))
    return out


def scan_files(
    targets: list[Path],
) -> tuple[int, list[tuple[Path, list[tuple[int, str]]]]]:
    """扫给定的文件列表，返回 (total_violations, per_file_details)。"""
    total = 0
    per_file: list[tuple[Path, list[tuple[int, str]]]] = []
    for path in targets:
        if not path.is_file():
            print(f"WARN: 目标文件不存在: {path}", file=sys.stderr)
            continue
        try:
            src = path.read_text(encoding="utf-8")
        except OSError as exc:
            print(f"WARN: 无法读 {path}: {exc}", file=sys.stderr)
            continue
        details = find_naked_single_quotes_with_lines(src)
        if details:
            per_file.append((path, details))
            total += len(details)
    return total, per_file


def main() -> int:
    parser = argparse.ArgumentParser(
        description="检测 CSS 中裸露单引号字符串相对 baseline 的漂移。",
    )
    parser.add_argument(
        "targets",
        nargs="*",
        help=(
            f"要守门的 CSS 文件（相对仓库根）；留空使用默认 {' '.join(DEFAULT_TARGETS)}"
        ),
    )
    parser.add_argument(
        "--baseline",
        type=int,
        default=DEFAULT_BASELINE,
        help=f'允许的"裸露"single-quote 数量上限（默认 {DEFAULT_BASELINE}）',
    )
    parser.add_argument(
        "--quiet",
        action="store_true",
        help="baseline 通过时不输出（pre-commit 友好）",
    )
    args = parser.parse_args()

    raw_targets: tuple[str, ...] = (
        tuple(args.targets) if args.targets else DEFAULT_TARGETS
    )
    targets = [(REPO_ROOT / t).resolve() for t in raw_targets]
    total, per_file = scan_files(targets)

    if total > args.baseline:
        print(
            f'❌ CSS 引号一致性漂移：发现 {total} 处"裸露"single-quote '
            f"(baseline {args.baseline})",
            file=sys.stderr,
        )
        for css_file, details in per_file:
            rel = css_file.relative_to(REPO_ROOT)
            for line_no, literal in details[:5]:
                preview = literal if len(literal) <= 80 else literal[:77] + "..."
                print(f"  {rel}:{line_no}: {preview}", file=sys.stderr)
            if len(details) > 5:
                print(
                    f"  {rel}: ... 共 {len(details)} 处违规（仅展示前 5 行）",
                    file=sys.stderr,
                )
        print(
            "\n如果是有意引入（例如需要 single-quote 字符串），请把 "
            "DEFAULT_BASELINE 改成新的允许值并附 PR 说明；否则把字符串改成 "
            'double-quote ("...")。',
            file=sys.stderr,
        )
        return 1

    if total < args.baseline:
        print(
            f"ℹ️ CSS 引号一致性已收敛：{total} < baseline {args.baseline}。"
            f"请把 DEFAULT_BASELINE 同步降到 {total} 防止回升。",
            file=sys.stderr,
        )
        return 0

    if not args.quiet:
        print(f"✅ CSS 引号一致性检查通过：{total} == baseline {args.baseline}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
