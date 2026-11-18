#!/usr/bin/env python3
"""CI 门禁：HTML 模板里不允许残留硬编码 CJK 文本节点或属性值。

``web_ui.html`` 中用户可见文案应通过 ``data-i18n*`` 属性绑定 locale key；
元素内英文仅为 fallback，运行时由 ``translateDOM()`` 覆盖。

用 ``HTMLParser`` 扫描：文本节点或属性值含 CJK 即违规；``<script>`` /
``<style>`` 内容跳过。同行 ``<!-- aiia:i18n-allow-cjk -->`` 可豁免。

退出码：``0`` 无违规；``1`` 有违规；``2`` 找不到 ``TEMPLATE_PATH``（此时报错，
不静默跳过）。
"""

from __future__ import annotations

import re
import sys
from html.parser import HTMLParser
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TEMPLATE_PATH = ROOT / "src" / "ai_intervention_agent" / "templates" / "web_ui.html"

CJK_RE = re.compile(
    r"["
    r"\u4e00-\u9fff"
    r"\u3040-\u309f"
    r"\u30a0-\u30ff"
    r"\uac00-\ud7af"
    r"]"
)
ALLOW_MARKER = "aiia:i18n-allow-cjk"


class CjkTemplateScanner(HTMLParser):
    """Walk the HTML template, recording CJK occurrences outside raw blocks."""

    _RAW_TAGS = {"script", "style"}

    def __init__(self, source_lines: list[str]) -> None:
        super().__init__(convert_charrefs=True)
        self._source_lines = source_lines
        self._raw_depth = 0
        self.violations: list[tuple[int, str, str]] = []

    def _line_exempt(self, line_number: int) -> bool:
        if 1 <= line_number <= len(self._source_lines):
            return ALLOW_MARKER in self._source_lines[line_number - 1]
        return False

    def _report(self, kind: str, text: str) -> None:
        line_number = self.getpos()[0]
        if self._line_exempt(line_number):
            return
        collapsed = " ".join(text.split())
        if not collapsed:
            return
        snippet = collapsed if len(collapsed) < 80 else collapsed[:77] + "..."
        self.violations.append((line_number, kind, snippet))

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        tag_lower = tag.lower()
        if tag_lower in self._RAW_TAGS:
            self._raw_depth += 1
        for name, value in attrs:
            if value is None:
                continue
            if CJK_RE.search(value):
                self._report(f"attribute {tag_lower}[{name}]", value)

    def handle_startendtag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        self.handle_starttag(tag, attrs)

    def handle_endtag(self, tag: str) -> None:
        if tag.lower() in self._RAW_TAGS and self._raw_depth > 0:
            self._raw_depth -= 1

    def handle_data(self, data: str) -> None:
        if self._raw_depth > 0:
            return
        if CJK_RE.search(data):
            self._report("text node", data)


def scan_template(path: Path) -> list[tuple[int, str, str]]:
    html = path.read_text(encoding="utf-8")
    source_lines = html.splitlines()
    parser = CjkTemplateScanner(source_lines)
    parser.feed(html)
    parser.close()
    return parser.violations


def main() -> int:
    if not TEMPLATE_PATH.exists():
        rel = TEMPLATE_PATH.relative_to(ROOT).as_posix()
        print(
            f"ERROR: HTML template not found: {rel}\n"
            f"  Absolute path: {TEMPLATE_PATH}\n"
            f"  A missing template is an error, not a pass. The script exits "
            f"with code 2 and does not skip the scan.\n"
            f"  If the template moved, update TEMPLATE_PATH in "
            f"scripts/check_i18n_html_coverage.py.\n"
            f"  If someone deleted it by mistake, restore it.",
            file=sys.stderr,
        )
        return 2
    violations = scan_template(TEMPLATE_PATH)
    for line, kind, snippet in violations:
        rel = TEMPLATE_PATH.relative_to(ROOT).as_posix()
        print(f"{rel}:{line}: hardcoded CJK in {kind}: {snippet!r}")
    if violations:
        print(
            f"\nFound {len(violations)} hardcoded CJK occurrence(s) in HTML template. "
            f"Replace user-visible text with a data-i18n* attribute and move the "
            f"Chinese copy into src/ai_intervention_agent/static/locales/zh-CN.json.",
            file=sys.stderr,
        )
        return 1
    print(f"OK: no hardcoded CJK in {TEMPLATE_PATH.relative_to(ROOT).as_posix()}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
