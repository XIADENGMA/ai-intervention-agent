"""SSE 断线后必须用 ``Last-Event-ID`` / ``last_event_id`` 补发 history。

服务端的缓冲与补发由 Rust 的录制向量锁住（``sse_bus``）。webview / extension 两端字面量由本文件锁住，避免静默丢事件。

The Rust cutover removed the Python code that this file tested. The tests of the Python event bus are gone. The vectors of the task events record them and the Rust tests replay them. The checks of the panel stay. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import sys
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))


class TestFrontendResumeLiterals(unittest.TestCase):
    """两端前端代码（webview-ui.js / extension.ts）的字面量回归。

    这一层用 file-grep，不做任何运行时模拟：
    - 浏览器 EventSource / Node http SSE 的 reconnect 路径用 unit test 模拟
      成本高，且会引入 jsdom 等重型依赖；
    - 真正容易引入回归的是 refactor 时不小心改了 query 名 / 变量名 /
      事件类型名，这种"字面量级漂移"用文本断言 catch 最直接。
    - 任何更深的运行时验证应该叠加 integration test，而不是替换这一层。
    """

    @classmethod
    def setUpClass(cls) -> None:
        cls.webview_ui = (
            REPO_ROOT / "packages" / "vscode" / "webview-ui.js"
        ).read_text(encoding="utf-8")
        cls.extension_ts = (
            REPO_ROOT / "packages" / "vscode" / "extension.ts"
        ).read_text(encoding="utf-8")
        cls.sse_parser_ts = (
            REPO_ROOT / "packages" / "vscode" / "sse-parser.ts"
        ).read_text(encoding="utf-8")

    # webview-ui.js（VS Code 扩展 webview 端）
    def test_webview_ui_tracks_last_event_id(self) -> None:
        self.assertIn("_lastEventId", self.webview_ui)
        self.assertIn("e.lastEventId", self.webview_ui)
        self.assertIn("last_event_id=", self.webview_ui)

    def test_webview_ui_handles_gap_warning(self) -> None:
        self.assertIn("gap_warning", self.webview_ui)
        # 同时接受单/双引号字面量：测试只锁「以字符串字面量形式提到 gap_warning
        # 事件名（区分于注释里写的字面单词）」，不锁引号风格。Prettier 默认双引号。
        self.assertRegex(self.webview_ui, r"['\"]gap_warning['\"]")

    # extension.ts（VS Code Node SSE 端）
    def test_extension_ts_tracks_last_event_id(self) -> None:
        self.assertIn("_lastEventId", self.extension_ts)
        self.assertIn("last_event_id=", self.extension_ts)
        # Node 端须手动解析 ``id:`` 行；extension.ts 消费 sse-parser 输出的 id。
        self.assertRegex(self.sse_parser_ts, r"['\"]id:['\"]")
        self.assertIn("sseEvent.id", self.extension_ts)

    def test_extension_ts_sets_last_event_id_header_on_reconnect(self) -> None:
        # SSE 标准 header（HTML Living Standard 4.13.4）：浏览器自动带
        # 但 Node 客户端必须手动设置
        self.assertIn("Last-Event-ID", self.extension_ts)

    def test_extension_ts_handles_gap_warning(self) -> None:
        self.assertIn("gap_warning", self.extension_ts)


if __name__ == "__main__":
    unittest.main()
