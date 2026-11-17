#!/usr/bin/env python3
"""检测 CSS 中 iOS 系统蓝硬编码，防止与项目品牌色漂移。

默认扫描 ``src/ai_intervention_agent/static/css/`` 下除 ``*.min.css`` 外的文件
（先剔除块注释再计数）：

* ``rgba(0, 122, 255, X)``，允许数量由 ``--baseline`` / ``DEFAULT_BASELINE`` 决定；
* hex 家族 ``#007aff``、``#0a84ff``、``#0056cc``、``#0045a0``，由
  ``--hex-baseline`` / ``DEFAULT_HEX_BASELINE`` 决定。

计数大于 baseline 时失败，应改用品牌色（如 dark ``#a855f7``、light ``#d97757``）
或 CSS 变量；计数低于 baseline 时通过，并提示把脚本里的默认 baseline 下调。
当前 baseline 是 ``0 (rgba decimal) + 0 (hex baseline)``。

用法::

    uv run python scripts/check_brand_color_consistency.py
    uv run python scripts/check_brand_color_consistency.py --baseline 50 --hex-baseline 5
    uv run python scripts/check_brand_color_consistency.py --root my/styles --quiet

退出码：``0`` 通过；``1`` 超过 baseline；``2`` ``--root`` 目录不存在，或命令行参数错误。
单个 CSS 文件读不了时，只打印警告并跳过这个文件。

pre-commit 可通过 local hook 在改动 ``src/ai_intervention_agent/static/css/*.css`` 时运行。
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

DEFAULT_ROOT = "src/ai_intervention_agent/static/css"


DEFAULT_BASELINE = 0


DEFAULT_HEX_BASELINE = 0


_IOS_BLUE_RE = re.compile(r"rgba?\s*\(\s*0\s*,\s*122\s*,\s*255\b")


_IOS_BLUE_HEX_RE = re.compile(r"#(?:007aff|0a84ff|0056cc|0045a0)\b", re.IGNORECASE)


_CSS_COMMENT_RE = re.compile(r"/\*.*?\*/", re.DOTALL)


def strip_css_comments(source: str) -> str:
    """删除 CSS 块注释。"""
    return _CSS_COMMENT_RE.sub("", source)


def count_ios_blue(text: str) -> int:
    """统计 ``text`` 内 iOS 蓝 ``rgba(0, 122, 255, X)`` 出现次数（已假设注释已剔除）。"""
    return len(_IOS_BLUE_RE.findall(text))


def count_ios_blue_hex(text: str) -> int:
    """统计 ``text`` 内 iOS 蓝家族 hex 形式出现次数（已假设注释已剔除）。"""
    return len(_IOS_BLUE_HEX_RE.findall(text))


def find_ios_blue_locations(text: str) -> list[tuple[int, str]]:
    """返回 ``[(line_number, line_content), ...]``。"""
    locations: list[tuple[int, str]] = []
    for lineno, line in enumerate(text.splitlines(), start=1):
        if _IOS_BLUE_RE.search(line):
            locations.append((lineno, line.strip()))
    return locations


def find_ios_blue_hex_locations(text: str) -> list[tuple[int, str]]:
    """返回 iOS 蓝 hex 匹配的 ``[(line_number, line_content), ...]``。"""
    locations: list[tuple[int, str]] = []
    for lineno, line in enumerate(text.splitlines(), start=1):
        if _IOS_BLUE_HEX_RE.search(line):
            locations.append((lineno, line.strip()))
    return locations


def scan_css_files(
    root: Path,
) -> tuple[
    int,
    dict[Path, list[tuple[int, str]]],
    int,
    dict[Path, list[tuple[int, str]]],
]:
    """递归扫描 ``root`` 下所有 ``*.css``（排除 ``*.min.css``）。"""
    rgba_total = 0
    rgba_per_file: dict[Path, list[tuple[int, str]]] = {}
    hex_total = 0
    hex_per_file: dict[Path, list[tuple[int, str]]] = {}
    for css_path in sorted(root.rglob("*.css")):
        if css_path.name.endswith(".min.css"):
            continue
        try:
            raw = css_path.read_text(encoding="utf-8")
        except OSError as exc:
            print(f"警告：跳过 {css_path}（{exc}）", file=sys.stderr)
            continue
        stripped = strip_css_comments(raw)

        rgba_count = count_ios_blue(stripped)
        if rgba_count > 0:
            rgba_per_file[css_path] = find_ios_blue_locations(stripped)
            rgba_total += rgba_count

        hex_count = count_ios_blue_hex(stripped)
        if hex_count > 0:
            hex_per_file[css_path] = find_ios_blue_hex_locations(stripped)
            hex_total += hex_count

    return rgba_total, rgba_per_file, hex_total, hex_per_file


def _build_arg_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description="检测 CSS 文件中 iOS 系统蓝硬编码相对 baseline 的漂移。"
    )
    parser.add_argument(
        "--root",
        default=DEFAULT_ROOT,
        help=f"扫描目录（默认 {DEFAULT_ROOT}）",
    )
    parser.add_argument(
        "--baseline",
        type=int,
        default=DEFAULT_BASELINE,
        help=(
            f"rgba decimal 形式 ``rgba(0, 122, 255, X)`` 的允许硬编码上限"
            f"（默认 {DEFAULT_BASELINE}）"
        ),
    )
    parser.add_argument(
        "--hex-baseline",
        type=int,
        default=DEFAULT_HEX_BASELINE,
        help=(
            f"hex 家族（``#007aff`` / ``#0a84ff`` / ``#0056cc`` / ``#0045a0``）"
            f"的允许硬编码上限（默认 {DEFAULT_HEX_BASELINE}）"
        ),
    )
    parser.add_argument(
        "--quiet",
        action="store_true",
        help="只在失败时输出（适合 pre-commit / CI）",
    )
    return parser


def _report_violation(
    label: str,
    pattern_human: str,
    total: int,
    baseline: int,
    per_file: dict[Path, list[tuple[int, str]]],
) -> None:
    """fail 路径输出工具：把超 baseline 的硬编码列表打到 stderr。"""
    print(
        f"❌ CSS 品牌色检查失败 ({label})：iOS 蓝硬编码数量 {total} > baseline {baseline}\n"
        f"   新增了 {total - baseline} 处 ``{pattern_human}``。\n"
        f"   请使用品牌色（dark mode 紫 #a855f7 / light mode Orange #d97757），\n"
        f"   或为新组件添加 ``[data-theme='light']`` override。\n",
        file=sys.stderr,
    )
    for path, locs in per_file.items():
        try:
            rel = path.relative_to(Path.cwd())
        except ValueError:
            rel = path
        print(f"   {rel}（{len(locs)} 处）：", file=sys.stderr)
        for lineno, line in locs[:5]:
            snippet = line if len(line) <= 100 else line[:97] + "..."
            print(f"     L{lineno}: {snippet}", file=sys.stderr)
        if len(locs) > 5:
            print(f"     ... 共 {len(locs)} 处，已截断显示", file=sys.stderr)


def main(argv: list[str] | None = None) -> int:
    parser = _build_arg_parser()
    args = parser.parse_args(argv)

    root = Path(args.root)
    if not root.exists():
        print(f"错误：扫描根目录不存在 → {root}", file=sys.stderr)
        return 2

    rgba_total, rgba_per_file, hex_total, hex_per_file = scan_css_files(root)

    failed = False

    if rgba_total > args.baseline:
        _report_violation(
            "rgba decimal",
            "rgba(0, 122, 255, X)",
            rgba_total,
            args.baseline,
            rgba_per_file,
        )
        failed = True
    if hex_total > args.hex_baseline:
        _report_violation(
            "hex 家族",
            "#007aff / #0a84ff / #0056cc",
            hex_total,
            args.hex_baseline,
            hex_per_file,
        )
        failed = True
    if failed:
        return 1

    if not args.quiet:
        if rgba_total < args.baseline:
            print(
                f"ℹ️  CSS 品牌色检查通过（rgba decimal 已降低）："
                f"iOS 蓝硬编码 {rgba_total} < baseline {args.baseline}\n"
                f"   你似乎重构掉了 {args.baseline - rgba_total} 处 ``rgba(0, 122, 255, X)``，\n"
                f"   建议把脚本里的 ``DEFAULT_BASELINE`` 同步降到 {rgba_total} 锁定本次进度。"
            )
        if hex_total < args.hex_baseline:
            print(
                f"ℹ️  CSS 品牌色检查通过（hex 家族已降低）："
                f"iOS 蓝硬编码 {hex_total} < baseline {args.hex_baseline}\n"
                f"   你似乎重构掉了 {args.hex_baseline - hex_total} 处 hex 家族 "
                f"(``#007aff`` / ``#0a84ff`` / ``#0056cc``)，\n"
                f"   建议把脚本里的 ``DEFAULT_HEX_BASELINE`` 同步降到 {hex_total} 锁定本次进度。"
            )
        if rgba_total == args.baseline and hex_total == args.hex_baseline:
            print(
                f"✅ CSS 品牌色检查通过："
                f"rgba decimal {rgba_total} (== baseline {args.baseline}), "
                f"hex {hex_total} (== baseline {args.hex_baseline})"
            )
    return 0


if __name__ == "__main__":
    sys.exit(main())
