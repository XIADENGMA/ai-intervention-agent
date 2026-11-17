#!/usr/bin/env python3
"""TODO 状态审计：读 TODO.md 与 CHANGELOG.md，输出映射表。

TODO.md 是本地 gitignored 笔记；发布说明里的 commit anchor 很少写明
「Closes TODO #X」，单靠复选框看不出某项是否已在 CHANGELOG 中体现。
脚本只读这两个文件，结果写到 stdout，不改磁盘。

用法::

    python scripts/audit_todo_status.py
    python scripts/audit_todo_status.py --md
    python scripts/audit_todo_status.py --strict

流程：解析 ``- [ ]`` / ``- [x]`` 行 → 抽关键词（如 BUG\\d+）→ 在
CHANGELOG 里搜 anchor → 打表。``--strict`` 时若有 open 项找不到
addressing commit 则 exit 1。
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
TODO_MD = REPO_ROOT / "TODO.md"
CHANGELOG_MD = REPO_ROOT / "CHANGELOG.md"


def parse_todos(todo_src: str) -> list[tuple[str, str, str]]:
    """从 TODO.md 提取所有 ``- [ ]`` / ``- [x]`` 项。"""
    out: list[tuple[str, str, str]] = []
    for line in todo_src.splitlines():
        m = re.match(r"^\s*-\s*\[([x ])\]\s*(.+)$", line)
        if not m:
            continue
        status = "done" if m.group(1).strip() == "x" else "open"
        text = m.group(2).strip()

        summary = re.sub(r"_?\(.*?已.*?\)_?$", "", text).strip()
        summary = re.sub(r"\s+", " ", summary)[:80]
        out.append((status, text, summary))
    return out


def extract_changelog_anchors(changelog_src: str) -> list[tuple[str, str]]:
    r"""从 CHANGELOG.md 提取所有 ``- \`\`xxx\`\``` commit anchor。"""
    out: list[tuple[str, str]] = []

    pattern = re.compile(r"^-\s+\*\*`([^`]+)`\*\*(.*?)$", re.MULTILINE)
    for m in pattern.finditer(changelog_src):
        anchor = m.group(1)

        end = min(m.start() + 800, len(changelog_src))
        desc = changelog_src[m.start() : end]
        out.append((anchor, desc))
    return out


def find_addressing_anchors(
    todo_summary: str, anchors: list[tuple[str, str]]
) -> list[str]:
    """按关键词在 CHANGELOG anchor 里匹配可能相关的 commit。"""

    keywords = []

    for m in re.finditer(r"\bBUG\d+\b", todo_summary):
        keywords.append(m.group(0))

    func_keywords = [
        ("下载按钮", "export-tasks"),
        ("发送系统自检通知", "remove-test"),
        ("活动面板", "remove-test"),
        ("重置设置", "reset-feedback-confirm"),
        ("二次确认", "reset-feedback-confirm"),
        ("footer", "footer-link"),
        ("AI Intervention Agent x.x.x", "footer-link"),
        ("插件", "footer-link-plugin"),
        ("vunknown", "version"),
        ("notification", "config-changed-notification"),
        ("通知", "config-changed-notification"),
        ("icon", "pwa-icon"),
        ("Resubmit prompt", "resubmit-prompt-maxlength"),
        ("Feedback suffix", "prompt-max-length"),
        ("字数限制", "prompt-max-length"),
    ]
    for k, anchor_hint in func_keywords:
        if k in todo_summary:
            keywords.append(anchor_hint)

    matches: list[str] = []
    for anchor, desc in anchors:
        for kw in keywords:
            if kw.lower() in (anchor + desc).lower() and anchor not in matches:
                matches.append(anchor)
    return matches


def render_table_plain(rows: list[dict[str, str]]) -> str:
    """Plain text 风格输出 (对齐列宽)。"""
    if not rows:
        return "(no TODO items)"
    cols = ["#", "STATUS", "TODO", "ADDRESSED BY"]
    widths = [3, 8, 60, 50]
    out = ["  ".join(f"{c:<{w}}" for c, w in zip(cols, widths, strict=True))]
    out.append("  ".join("-" * w for w in widths))
    for i, r in enumerate(rows, 1):
        row_vals = (str(i), r["status"], r["todo"][:60], r["addressed_by"][:50])
        out.append(
            "  ".join(f"{val:<{w}}" for val, w in zip(row_vals, widths, strict=True))
        )
    return "\n".join(out)


def render_table_md(rows: list[dict[str, str]]) -> str:
    """GitHub markdown 表格风格输出。"""
    if not rows:
        return "(no TODO items)"
    out = ["| # | Status | TODO snippet | Addressing commits |"]
    out.append("|---|--------|--------------|--------------------|")
    for i, r in enumerate(rows, 1):
        td = r["todo"].replace("|", r"\|")[:80]
        addr = r["addressed_by"].replace("|", r"\|")
        out.append(f"| {i} | {r['status']} | {td} | {addr} |")
    return "\n".join(out)


def main() -> int:
    parser = argparse.ArgumentParser(
        description="TODO 状态审计：扫描 TODO.md 和 CHANGELOG.md，输出 TODO 与提交的对应表",
    )
    parser.add_argument(
        "--md",
        action="store_true",
        help="输出 GitHub Markdown 格式（默认是纯文本）",
    )
    parser.add_argument(
        "--strict",
        action="store_true",
        help="有 TODO 项找不到对应的提交时，以退出码 1 结束",
    )
    args = parser.parse_args()

    if not TODO_MD.exists():
        print(
            "warn: TODO.md 不存在 (它是 .gitignored 的 user scratchpad)。"
            "本工具需要 user 本地有 TODO.md。",
            file=sys.stderr,
        )
        return 0

    todo_src = TODO_MD.read_text(encoding="utf-8")
    changelog_src = CHANGELOG_MD.read_text(encoding="utf-8")

    todos = parse_todos(todo_src)
    anchors = extract_changelog_anchors(changelog_src)

    rows: list[dict[str, str]] = []
    untracked_count = 0
    for status, _raw, summary in todos:
        status_emoji = "[x] DONE" if status == "done" else "[ ] OPEN"
        addressing = find_addressing_anchors(summary, anchors)
        if addressing:
            addressed_by = ", ".join(addressing[:3])
            if len(addressing) > 3:
                addressed_by += f" (+{len(addressing) - 3} more)"
        else:
            addressed_by = "(none found)" if status == "open" else "(未追踪到 anchor)"
            if status == "open":
                untracked_count += 1
        rows.append(
            {
                "status": status_emoji,
                "todo": summary,
                "addressed_by": addressed_by,
            }
        )

    if args.md:
        print(render_table_md(rows))
    else:
        print(render_table_plain(rows))

    print(
        f"\n# Summary: {len(todos)} TODO items, "
        f"{sum(1 for r in rows if 'DONE' in r['status'])} done, "
        f"{sum(1 for r in rows if 'OPEN' in r['status'])} open, "
        f"{untracked_count} open without addressing commit"
    )

    if args.strict and untracked_count > 0:
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
