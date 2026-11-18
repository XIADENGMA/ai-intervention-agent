#!/usr/bin/env python3
"""检查 staged 的 CHANGELOG.md 改动，有没有大面积落在 ``[Unreleased]`` 之外。

一次提交在已发布版本的段落里改动的行数超过阈值（默认 100）就失败。这样，整段格式化
或历史整理不会和功能改动混在同一个 diff 里。

做法：读 ``git diff --cached`` 里 ``CHANGELOG.md`` 的 ``+``/``-`` 行，按
``## [Unreleased]`` 和 ``## [vX.Y.Z]`` 标题把行号对应到段落，累加已发布版本段落
的改动行数。

只看 staged 的 diff，不读工作区。``CHANGELOG.md`` 没有 staged 改动时，直接返回 ``0``。
加 ``--allow-massive-changelog-rewrite`` 可以放行，同时向 stderr 打印 WARNING。

退出码：``0`` 没触发、没超过阈值，或已放行；``1`` 超过阈值；``2`` ``--threshold`` 不合法。

只依赖 ``git`` 命令，没有第三方包。
"""

from __future__ import annotations

import argparse
import re
import subprocess
import sys
from pathlib import Path

_DEFAULT_THRESHOLD = 100
"""默认阈值：已发布版本的段落最多改 100 行。

给已发布版本的段落做小修（拼写、链接）一般不到 50 行。超过 100 行，通常是批量
格式化或大段重写。这两种改动都应该单独提交，方便评审。"""

_UNRELEASED_HEADER_RE = re.compile(r"^## \[Unreleased\]\s*$", re.MULTILINE)
"""``## [Unreleased]`` 区段标题正则。"""

_RELEASE_HEADER_RE = re.compile(r"^## \[v?\d+\.\d+\.\d+\]", re.MULTILINE)
"""任意 ``## [vX.Y.Z]`` / ``## [X.Y.Z]`` release 区段标题正则。"""


def _repo_root() -> Path:
    return Path(__file__).resolve().parents[1]


def _run_git(args: list[str]) -> str:
    """跑 ``git`` 命令，返回 stdout（utf-8，剥 trailing newline）。"""
    result = subprocess.run(
        ["git", *args],
        check=True,
        capture_output=True,
        text=True,
        cwd=_repo_root(),
    )
    return result.stdout


def _is_changelog_staged() -> bool:
    """``git diff --cached --name-only`` 包含 CHANGELOG.md？"""
    try:
        names = _run_git(["diff", "--cached", "--name-only"])
    except subprocess.CalledProcessError:
        return False
    return "CHANGELOG.md" in names.splitlines()


def _staged_changelog_diff_lines() -> list[tuple[int, str, str]]:
    """返回 ``CHANGELOG.md`` 在 ``git diff --cached`` 里的所有 ``+``/``-`` 行。"""
    try:
        diff = _run_git(["diff", "--cached", "--unified=0", "--", "CHANGELOG.md"])
    except subprocess.CalledProcessError:
        return []

    result: list[tuple[int, str, str]] = []
    new_lineno = 0
    in_hunk = False
    for line in diff.splitlines():
        if line.startswith("@@"):
            m = re.match(r"^@@ -\d+(?:,\d+)? \+(\d+)(?:,\d+)? @@", line)
            if m:
                new_lineno = int(m.group(1))
            in_hunk = True
            continue
        if not in_hunk:
            # 第一个 hunk 之前是文件头（``diff --git``、``index``、``---``、``+++``）。
            continue
        # hunk 里只看首字符判断行类型。文件里的列表项 ``- text`` 被删掉时，
        # diff 里写成 ``-- text``，不能当文件头跳过。
        if line.startswith("+"):
            result.append((new_lineno, "+", line[1:]))
            new_lineno += 1
        elif line.startswith("-"):
            result.append((new_lineno, "-", line[1:]))
        elif not line.startswith("\\"):
            new_lineno += 1
    return result


def _release_sections_in_staged_file() -> list[tuple[int, int, str]]:
    """读取 staged 版本 CHANGELOG.md，返回 release 区段范围列表。"""
    try:
        text = _run_git(["show", ":CHANGELOG.md"])
    except subprocess.CalledProcessError:
        return []

    lines = text.splitlines()
    sections: list[tuple[int, str]] = []
    for idx, line in enumerate(lines, start=1):
        if _UNRELEASED_HEADER_RE.match(line):
            sections.append((idx, "unreleased"))
        elif _RELEASE_HEADER_RE.match(line):
            m = re.match(r"^## \[(v?\d+\.\d+\.\d+)\]", line)
            label = m.group(1) if m else "unknown"
            sections.append((idx, label))

    ranges: list[tuple[int, int, str]] = []
    total = len(lines)
    for i, (start, label) in enumerate(sections):
        end = sections[i + 1][0] - 1 if i + 1 < len(sections) else total
        ranges.append((start, end, label))
    return ranges


def _classify_line_section(
    lineno: int, ranges: list[tuple[int, int, str]]
) -> str | None:
    """把 diff 中 new-file 视角的行号定位到对应 release 区段标签。"""
    for start, end, label in ranges:
        if start <= lineno <= end:
            return label
    return None


def _count_non_unreleased_lines(
    diff_lines: list[tuple[int, str, str]],
    ranges: list[tuple[int, int, str]],
) -> int:
    """统计落在"非 Unreleased"区段的 ``+``/``-`` 行总数。"""
    count = 0
    for lineno, _kind, _payload in diff_lines:
        section = _classify_line_section(lineno, ranges)
        if section is None:
            continue
        if section != "unreleased":
            count += 1
    return count


def _build_arg_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="check_changelog_diff_scope.py",
        description=(
            "检查一次提交对 CHANGELOG.md 里已发布版本段落（[Unreleased] 以外）的"
            f"改动行数，超过阈值（默认 {_DEFAULT_THRESHOLD} 行）就失败。"
            "格式化和历史整理请单独提交。"
        ),
    )
    parser.add_argument(
        "--threshold",
        type=int,
        default=_DEFAULT_THRESHOLD,
        help=f"已发布版本段落的改动行数上限（默认 {_DEFAULT_THRESHOLD}）",
    )
    parser.add_argument(
        "--allow-massive-changelog-rewrite",
        action="store_true",
        default=False,
        help=(
            "紧急放行：确实要整体重写已发布版本的段落时才用。"
            "会向 stderr 打印一条 WARNING，让评审者看到这次提交绕过了检查。"
        ),
    )
    return parser


def main(argv: list[str] | None = None) -> int:
    args = _build_arg_parser().parse_args(argv)
    if args.threshold < 0:
        print("--threshold 不能为负数", file=sys.stderr)
        return 2

    if not _is_changelog_staged():
        return 0

    diff_lines = _staged_changelog_diff_lines()
    if not diff_lines:
        return 0

    ranges = _release_sections_in_staged_file()
    if not ranges:
        print(
            "WARNING (check_changelog_diff_scope): 无法解析 CHANGELOG.md 的段落结构，"
            "本次不检查。",
            file=sys.stderr,
        )
        return 0

    non_unreleased = _count_non_unreleased_lines(diff_lines, ranges)
    if non_unreleased <= args.threshold:
        return 0

    if args.allow_massive_changelog_rewrite:
        print(
            "WARNING (check_changelog_diff_scope): 已发布版本的段落改动了 "
            f"{non_unreleased} 行，超过阈值 {args.threshold}。"
            "因为加了 --allow-massive-changelog-rewrite，本次放行。",
            file=sys.stderr,
        )
        return 0

    print(
        "FAIL (check_changelog_diff_scope): 这次提交改动了 CHANGELOG.md 里"
        f"已发布版本的段落 {non_unreleased} 行，超过阈值 {args.threshold}。\n\n"
        "可能的原因和做法：\n"
        "  1. markdownlint 的自动格式化改动混进了功能提交。\n"
        "     → 撤销这些改动，另开一个提交，例如 `:art: chore(changelog): "
        "normalize markdownlint formatting in <region>`。\n"
        "  2. 你有意整理旧版本的段落。\n"
        "     → 同样单独提交，让评审者一眼分清「历史整理」和「功能改动」。\n"
        "  3. 这次确实要同时大改历史段落。\n"
        "     → 加 `--allow-massive-changelog-rewrite`（会向 stderr 打印 WARNING）。\n",
        file=sys.stderr,
    )
    return 1


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
