#!/usr/bin/env python3
"""打印 CHANGELOG.md 里某个版本的发布说明，给 GitHub Release 的正文用。

用法::

    python scripts/release_notes.py v1.9.2
    python scripts/release_notes.py 1.9.2 --repo XIADENGMA/ai-intervention-agent
    python scripts/release_notes.py Unreleased    # 预览还没发布的内容

取 ``## [1.9.2]`` 标题到下一个 ``## [`` 标题之间的正文，不含标题行。打印前做两件事：

1. 把折行的段落和列表项接成一行。GitHub 的 Release 页把正文里的单个换行显示成换行符，
   不接起来，句子会在中间断开。
2. 正文超过 ``--max-chars``（默认 100000；GitHub 的上限是 125000）时，在最后一个完整的
   行处截断，末尾加一行指向完整 CHANGELOG 的链接。

退出码：``0`` 成功，正文打印到 stdout；``1`` 读不到文件、没有这个版本的段落，或者段落是
空的（原因打印到 stderr）。

只用标准库。``release.yml`` 直接用 ``python3`` 运行它。
"""

from __future__ import annotations

import argparse
import io
import os
import re
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent

DEFAULT_MAX_CHARS = 100_000
"""Release 正文的字符数上限。GitHub 允许 125000，余量留给自动生成的说明和截断提示。"""

_FENCE_RE = re.compile(r"^\s*(?:```|~~~)")
_HEADING_RE = re.compile(r"^\s{0,3}#{1,6}(?:\s|$)")
_LIST_ITEM_RE = re.compile(r"^\s*(?:[-*+]|\d{1,9}[.)])(?:\s|$)")
_RULE_RE = re.compile(r"^\s{0,3}(?:(?:-\s*){3,}|(?:\*\s*){3,}|(?:_\s*){3,}|=+\s*)$")
_VERSION_PREFIX_RE = re.compile(r"^[vV](?=\d)")

# 一行 HTML 自成一块的三种写法（CommonMark 的 HTML 块）：注释；块级标签开头；整行只有
# 一个标签（比如 ``<br>``）。``<code>x</code> 后面还有字`` 这样的行内标签开头的行是正文。
_BLOCK_TAGS = (
    "address|article|aside|base|basefont|blockquote|body|caption|center|col|colgroup|dd|"
    "details|dialog|dir|div|dl|dt|fieldset|figcaption|figure|footer|form|frame|frameset|"
    "h[1-6]|head|header|hr|html|iframe|legend|li|link|main|menu|menuitem|nav|noframes|ol|"
    "optgroup|option|p|param|pre|script|search|section|style|summary|table|tbody|td|"
    "textarea|tfoot|th|thead|title|tr|track|ul"
)
_HTML_BLOCK_RE = re.compile(
    rf"^\s{{0,3}}(?:<!--|</?(?:{_BLOCK_TAGS})(?:\s|/?>|$)|</?[A-Za-z][A-Za-z0-9-]*(?:\s[^<>]*)?/?>\s*$)",
    re.IGNORECASE,
)


def _is_standalone(line: str) -> bool:
    """这一行自成一块（标题、分隔线、表格、引用、HTML），下一行不能接在它后面。"""
    return bool(
        _HEADING_RE.match(line)
        or _RULE_RE.match(line)
        or _HTML_BLOCK_RE.match(line)
        or line.lstrip().startswith(("|", ">"))
    )


def extract_section(text: str, version: str) -> str | None:
    """返回 ``## [version]`` 段落的正文（不含标题行）；没有这个段落时返回 ``None``。

    段落到下一个 ``## [`` 标题为止。围栏代码块里的行不算标题。
    """
    heading = re.compile(rf"^## \[{re.escape(version)}\](?:\s|$)")
    lines = text.splitlines()
    start: int | None = None
    in_fence = False
    for index, line in enumerate(lines):
        if _FENCE_RE.match(line):
            in_fence = not in_fence
            continue
        if in_fence:
            continue
        if start is None:
            if heading.match(line):
                start = index + 1
        elif line.startswith("## ["):
            return "\n".join(lines[start:index]).strip("\n")
    if start is None:
        return None
    return "\n".join(lines[start:]).strip("\n")


def unwrap(body: str) -> str:
    """把折行的段落和列表项接成一行。

    围栏代码块、标题、分隔线、表格、引用和 HTML 原样保留；下一行是列表项或标题时不接；
    行尾有两个空格或反斜杠（Markdown 的强制换行）时也不接。
    """
    out: list[str] = []
    in_fence = False
    open_text = False  # 上一行是正文，下一行可以接在它后面
    for raw in body.splitlines():
        line = raw.rstrip("\r")
        if _FENCE_RE.match(line):
            in_fence = not in_fence
            out.append(line)
            open_text = False
            continue
        if in_fence:
            out.append(line)
            continue
        if not line.strip():
            out.append("")
            open_text = False
            continue
        hard_break = line.endswith(("  ", "\\"))
        if (
            open_text
            and not out[-1].endswith(("  ", "\\"))
            and not _LIST_ITEM_RE.match(line)
            and not _is_standalone(line)
        ):
            out[-1] = (
                out[-1] + " " + line.strip() + ("  " if line.endswith("  ") else "")
            )
            continue
        out.append(line if hard_break else line.rstrip())
        open_text = not _is_standalone(line)
    return "\n".join(out)


def fit(body: str, limit: int, footer: str) -> str:
    """正文不超过 ``limit`` 个字符时原样返回，否则截断。

    在最后一个放得下的整行处截断（``unwrap`` 之后一个列表项就是一行），不留没有内容的
    标题和没闭合的代码块，再接上 ``footer``。
    """
    if len(body) <= limit:
        return body
    room = max(limit - len(footer) - 2, 0)
    kept: list[str] = []
    used = 0
    fence_opened_at: int | None = None
    for line in body.split("\n"):
        if used + len(line) + 1 > room:
            break
        if _FENCE_RE.match(line):
            fence_opened_at = None if fence_opened_at is not None else len(kept)
        kept.append(line)
        used += len(line) + 1
    if fence_opened_at is not None:
        del kept[fence_opened_at:]
    while kept and (not kept[-1].strip() or _HEADING_RE.match(kept[-1])):
        kept.pop()
    return ("\n".join(kept) + "\n\n" + footer) if kept else footer


def footer_for(tag: str, repo: str) -> str:
    """截断时附在末尾的一行。有 ``repo`` 时带指向这个 tag 的 CHANGELOG 的链接。"""
    if repo:
        return (
            "The rest of this section is in the "
            f"[full changelog](https://github.com/{repo}/blob/{tag}/CHANGELOG.md)."
        )
    return "The rest of this section is in CHANGELOG.md."


def build_notes(
    text: str, tag: str, repo: str = "", max_chars: int = DEFAULT_MAX_CHARS
) -> str:
    """CHANGELOG 全文 → 这个 tag 的发布说明。没有段落或段落是空的时抛 ``LookupError``。"""
    version = _VERSION_PREFIX_RE.sub("", tag)
    section = extract_section(text, version)
    if section is None:
        raise LookupError(f"CHANGELOG.md 里没有 `## [{version}]` 段落")
    if not section.strip():
        raise LookupError(f"CHANGELOG.md 的 `## [{version}]` 段落是空的")
    return fit(unwrap(section), max_chars, footer_for(tag, repo))


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="打印 CHANGELOG.md 里某个版本的发布说明，给 GitHub Release 的正文用。",
        epilog="退出码：0 成功；1 读不到文件、没有这个版本的段落，或者段落是空的。",
    )
    parser.add_argument(
        "tag",
        help="版本标签，例如 v1.9.2（开头的 v 可有可无）；写 Unreleased 可预览还没发布的内容",
    )
    parser.add_argument(
        "--changelog",
        type=Path,
        default=REPO_ROOT / "CHANGELOG.md",
        help="CHANGELOG 文件（默认：仓库根目录的 CHANGELOG.md）",
    )
    parser.add_argument(
        "--repo",
        default=os.environ.get("GITHUB_REPOSITORY", ""),
        help="OWNER/REPO，用来写截断提示里的链接（默认：环境变量 GITHUB_REPOSITORY）",
    )
    parser.add_argument(
        "--max-chars",
        type=int,
        default=DEFAULT_MAX_CHARS,
        help=f"正文最多多少个字符（默认 {DEFAULT_MAX_CHARS}）",
    )
    args = parser.parse_args(argv)

    try:
        text = args.changelog.read_text(encoding="utf-8")
    except OSError as exc:
        print(f"读不到 {args.changelog}：{exc}", file=sys.stderr)
        return 1
    try:
        notes = build_notes(text, args.tag, args.repo, args.max_chars)
    except LookupError as exc:
        print(str(exc), file=sys.stderr)
        return 1

    if isinstance(sys.stdout, io.TextIOWrapper):
        sys.stdout.reconfigure(encoding="utf-8")
    print(notes)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
