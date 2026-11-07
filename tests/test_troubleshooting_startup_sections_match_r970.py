"""R970 回归护栏：故障排查第 1、2 节里教的命令和给的时间，与程序本身一致。

背景：

- 第 1 节教人“找配置文件位置：``ai-intervention-agent --help``（看版本 / 二进制路径）、
  ``uvx ai-intervention-agent``（启动 banner 含 ``config_file_path=...``）”。``--help`` 只打印
  用法；启动横幅 ``event=server.boot`` 只有版本、传输、Python 和中间件，没有
  ``config_file_path``——而且 ``uvx ai-intervention-agent`` 会作为 stdio MCP 服务一直等着。
  能说出配置文件的是 ``--print-config``：它把合并后的配置作为 JSON 打出来，
  ``config_file_path`` 就在里面。
- 第 2 节说面板“每秒轮询”（英文版：轮询），“URL 通了大约 2 秒内就渲染”。面板的轮询从 2 秒
  起退避到 30 秒；服务端连不上时事件流最长每 5 秒重连一次（R926），连上就立刻读一次任务
  列表——所以是大约 5 秒。

现在两种语言都照程序写。这个模块检查这两处文字，并确认 ``--print-config`` 真的输出
``config_file_path``、面板真的按 5 秒的上限重连并在连上时读列表。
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
