"""故障排查文档第 1、2 节里的命令和时间须与程序一致。

配置文件路径应通过 ``--print-config`` 的 JSON 读出，不是启动 banner。面板重连间隔上限
约 5 秒。本文件核对 ``docs/troubleshooting`` 文案，并验证 ``--print-config`` 与面板行为。

The Rust cutover removed the Python code that this file tested. The three checks of the Python entry point are gone. The checks of the five second rule stay. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
WEBVIEW_UI_JS = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"
CASES = ("troubleshooting.md", "troubleshooting.zh-CN.md")


def _section(name: str, number: int) -> str:
    text = (REPO_ROOT / "docs" / name).read_text("utf-8")
    start = text.index(f"\n## {number}. ")
    return text[start : text.index(f"\n## {number + 1}. ", start)]


class TestSectionTwoGivesTheRealWait(unittest.TestCase):
    def test_both_languages_say_about_five_seconds(self) -> None:
        for name in CASES:
            section = re.sub(r"\s+", " ", _section(name, 2))
            with self.subTest(doc=name):
                self.assertRegex(section, r"5 (seconds|秒)")
                self.assertNotIn("~2 seconds", section)
                self.assertNotIn("2 秒内", section)
                self.assertNotIn("每秒轮询", section)

    def test_the_panel_reconnects_within_five_seconds_and_reads_on_open(self) -> None:
        source = WEBVIEW_UI_JS.read_text("utf-8")
        self.assertIn("const SSE_RECONNECT_MAX_MS = 5000", source)
        onopen = source[source.index("source.onopen = function () {") :]
        onopen = onopen[: onopen.index("source.addEventListener('task_changed'")]
        self.assertIn("pollAllData('sse-open')", onopen)


if __name__ == "__main__":
    unittest.main()
