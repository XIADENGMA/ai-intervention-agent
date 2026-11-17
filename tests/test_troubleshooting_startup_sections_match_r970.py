"""故障排查文档第 1、2 节里的命令和时间须与程序一致。

配置文件路径应通过 ``--print-config`` 的 JSON 读出，不是启动 banner。面板重连间隔上限
约 5 秒。本文件核对 ``docs/troubleshooting`` 文案，并验证 ``--print-config`` 与面板行为。
"""

from __future__ import annotations

import io
import json
import re
import unittest
from contextlib import redirect_stdout
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
WEBVIEW_UI_JS = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"
CASES = ("troubleshooting.md", "troubleshooting.zh-CN.md")


def _section(name: str, number: int) -> str:
    text = (REPO_ROOT / "docs" / name).read_text("utf-8")
    start = text.index(f"\n## {number}. ")
    return text[start : text.index(f"\n## {number + 1}. ", start)]


class TestSectionOneFindsTheConfigFile(unittest.TestCase):
    def test_both_languages_use_print_config(self) -> None:
        for name in CASES:
            section = _section(name, 1)
            with self.subTest(doc=name):
                self.assertIn("ai-intervention-agent --print-config", section)
                self.assertIn("uvx ai-intervention-agent --print-config", section)
                self.assertIn("config_file_path", section)
                self.assertNotIn("config_file_path=", section)
                self.assertNotRegex(section, r"ai-intervention-agent --help\s+#")

    def test_print_config_names_the_config_file(self) -> None:
        from ai_intervention_agent import server

        out = io.StringIO()
        with redirect_stdout(out):
            code = server._print_effective_config()
        self.assertEqual(code, 0)
        self.assertIn("config_file_path", json.loads(out.getvalue()))

    def test_the_boot_banner_has_no_config_file_path(self) -> None:
        source = (REPO_ROOT / "src" / "ai_intervention_agent" / "server.py").read_text(
            "utf-8"
        )
        banner = source[source.index('f"event=server.boot') :]
        banner = banner[: banner.index(")")]
        self.assertNotIn("config_file", banner)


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
