"""VS Code webview 的任务列表轮询须用 6s abort 超时。

无超时时 ``fetch`` 可永久挂起并冻结轮询链。``webview-ui.js`` 须声明
``POLL_TASKS_TIMEOUT_MS = 6000``，用它作 ``setTimeout`` 的延迟去 ``abort`` 本轮请求，
并在响应到达后 ``clearTimeout``。

The Rust cutover removed the Python code that this file tested. Only the VS Code panel checks stay. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
VSCODE_WEBVIEW_UI_JS = REPO_ROOT / "packages" / "vscode" / "webview-ui.js"


class TestThePanelTasksPollTimeout(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.text = VSCODE_WEBVIEW_UI_JS.read_text(encoding="utf-8")

    def test_the_hard_timeout_is_six_seconds(self) -> None:
        match = re.search(r"\bPOLL_TASKS_TIMEOUT_MS\s*=\s*(\d+)\b", self.text)
        self.assertIsNotNone(match, "webview-ui.js must declare POLL_TASKS_TIMEOUT_MS")
        assert match is not None
        self.assertEqual(int(match.group(1)), 6000)

    def test_the_timeout_aborts_the_request_it_belongs_to(self) -> None:
        match = re.search(
            r"setTimeout\s*\(\s*\(\s*\)\s*=>\s*\{(?P<cb>.*?)\}\s*,\s*"
            r"POLL_TASKS_TIMEOUT_MS\s*\)",
            self.text,
            re.DOTALL,
        )
        self.assertIsNotNone(match, "the poll must schedule an abort after the timeout")
        assert match is not None
        self.assertIn("abort()", match.group("cb"))
        # a throwing abort must not break the poll
        self.assertIn("try", match.group("cb"))

    def test_the_timer_is_cleared_when_the_response_arrives(self) -> None:
        self.assertRegex(self.text, r"clearTimeout\(\s*tasksTimeoutId\s*\)")


if __name__ == "__main__":
    unittest.main()
