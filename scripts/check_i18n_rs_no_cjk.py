#!/usr/bin/env python3
"""CI 门禁：禁止 Rust 页面源码里出现硬编码的中文/日文/韩文字符串字面量。

背景
----
页面（``crates/aiia-ui*``）的用户可见文本全部走 i18n key + locale JSON。locale 是唯一真源，
Rust 源码里就不该有中文/日文/韩文（CJK Unified Ideographs、Hiragana、Katakana、Hangul）的
字符串字面量。这条规则和 ``check_i18n_js_no_cjk.py`` 对 JS 的规则一致。

允许什么
--------
- 注释里的 CJK：``//``、``///``、``//!`` 和 ``/* */``（Rust 的块注释可以嵌套）。注释是写给开发者
  的文档。
- 测试代码里的 CJK：``#[cfg(test)]`` 或 ``#[test]`` 后面的整个条目（常见的是文件末尾的
  ``mod tests { ... }``）、``#![cfg(test)]`` 开头的文件、``#[cfg(test)] mod name;`` 声明的
  文件（``name.rs`` 或 ``name/mod.rs``）及其目录下的全部文件，以及路径里有 ``tests`` 目录或
  文件名是 ``tests.rs`` 的文件。测试要用真实的中文去验证翻译、转码和计数。
- 字符范围的两端：``('\\u{3400}'..='\\u{9fff}').contains(&c)`` 这种写法是在判断一段文字是不是
  中文，字符本身不是文本。JS 里的同类写法是正则字面量，也不在检查之列。
- 显式豁免：字面量所在的那一行带有 ``// aiia:i18n-allow-cjk`` 注释。和 JS、TS 的脚本用同一个
  标记。请谨慎使用。
- 已知字面量表 ``KNOWN_LITERALS``：``crates/`` 里已有、但还没有加豁免标记的字面量。表里现在只有
  ``i18n/format.rs`` 的 ``"\\u{548c}"``（中文列表的连接词，对应 ``i18n.js`` 里带豁免标记的 ``'和'``）。
  那一行加上 ``// aiia:i18n-allow-cjk`` 以后，把这一项从表里删掉。

不允许什么
----------
非测试代码里的字符串字面量和字符字面量只要含 CJK 就报告：普通字符串、原始字符串
（``r"…"``、``r#"…"#``）、带 ``b`` 或 ``c`` 前缀的字符串、字符 ``'中'``，以及写成转义的
``"\\u{4e2d}"``（先还原再判断，所以转义也躲不过）。

没有覆盖的东西：标识符里的 CJK（交给 rustc 的 ``non_ascii_idents`` lint）、``include_str!``
引入的文件（locale JSON 本来就是中文的归宿），以及 ``crates/aiia-ui*`` 之外的 crate。

实现细节
--------
扫描 ``crates/aiia-ui*/src`` 下的 ``.rs`` 文件（含子目录）。字面量、注释和测试代码由
``scripts/rs_source_scan.py`` 的词法扫描器识别，不用正则猜：字符串里的 ``//``、原始字符串里
的引号、生命周期 ``'a`` 都不会让后面的配对错位。

退出码
------
- 0：没有硬编码 CJK 字面量。
- 1：至少有一个违反项；逐行输出位置与内容。
- 2：找不到 ``crates/aiia-ui*/src``（此时报错，不静默通过）。
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from rs_source_scan import rust_sources, string_literals

ROOT = Path(__file__).resolve().parent.parent

SCAN_GLOB = "crates/aiia-ui*/src"

CJK_RE = re.compile(
    r"["
    r"\u4e00-\u9fff"
    r"\u3040-\u309f"
    r"\u30a0-\u30ff"
    r"\uac00-\ud7af"
    r"]"
)

ALLOW_MARKER = "aiia:i18n-allow-cjk"

#: Literals that are in the page crates now and carry no marker yet: ``{file: {literal: why}}``.
KNOWN_LITERALS: dict[str, dict[str, str]] = {
    "crates/aiia-ui-core/src/i18n/format.rs": {
        "和": "the Chinese word for and in list_text, a port of formatList in i18n.js (marked there)",
    },
}


def scan_roots(root: Path = ROOT) -> list[Path]:
    """The ``src`` directories of the page crates."""
    return sorted(path for path in root.glob(SCAN_GLOB) if path.is_dir())


def scan_file(path: Path, known: dict[str, str] | None = None) -> list[tuple[int, str]]:
    """``(line, literal)`` of each hard-coded CJK literal outside test code in ``path``.

    ``known`` maps the literals of this file that are allowed without a marker to the reason."""
    try:
        src = path.read_text(encoding="utf-8")
    except FileNotFoundError:
        return []
    lines = src.split("\n")
    allowed = known or {}
    return [
        (literal.line, literal.text)
        for literal in string_literals(src)
        if not literal.in_test
        and not literal.range_end
        and CJK_RE.search(literal.text)
        and literal.text not in allowed
        and ALLOW_MARKER not in lines[literal.line - 1]
    ]


def collect_violations(root: Path = ROOT) -> list[tuple[Path, int, str]]:
    offenders: list[tuple[Path, int, str]] = []
    for path in rust_sources(root, (SCAN_GLOB,)):
        known = KNOWN_LITERALS.get(path.relative_to(root).as_posix())
        for line, literal in scan_file(path, known):
            offenders.append((path, line, literal))
    return offenders


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument(
        "--root",
        type=Path,
        default=ROOT,
        help="仓库根目录（默认是本脚本所在仓库；给测试用）。",
    )
    args = parser.parse_args(argv)
    root: Path = args.root.resolve()

    if not scan_roots(root):
        print(
            f"ERROR: no page crate sources found: {SCAN_GLOB} under {root}\n"
            f"  A missing directory is an error, not a pass. The script exits "
            f"with code 2 and does not skip the scan.",
            file=sys.stderr,
        )
        return 2

    violations = collect_violations(root)
    for path, line, literal in violations:
        rel = path.relative_to(root).as_posix()
        snippet = literal if len(literal) < 80 else literal[:77] + "..."
        print(f"{rel}:{line}: hardcoded CJK string literal: {snippet!r}")
    if violations:
        print(
            f"\nFound {len(violations)} hardcoded CJK string literal(s) in Rust page "
            f"sources. Move user-visible text to locale JSON and look it up by key, or "
            f"tag the line with '// {ALLOW_MARKER}' if the literal is deliberately "
            f"hardcoded. Test code and comments are exempt.",
            file=sys.stderr,
        )
        return 1
    print("OK: no hardcoded CJK string literals in Rust page sources")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
