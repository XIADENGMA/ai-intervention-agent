"""选项列表须由 ``updateOptionsDisplay`` 单一渲染；``loadConfig`` 不得用 inline display 绕过 ``.hidden``。

``loadTaskDetails`` 失败时轮询应根据 ``lastLoadedDetailsTaskId`` 重试，避免选项长期不可见。

The Rust cutover removed the Python code that this file tested. Only the `.hidden` rule of the stylesheet stays. The record is docs/rust-rewrite/cutover/tests-done-b.tsv.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
CSS_PATH = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "css" / "main.css"


class TestScriptOrderContract(unittest.TestCase):
    """委托前提：multi_task.js（定义 updateOptionsDisplay）先于 app.js。"""

    def test_hidden_class_still_important(self) -> None:
        # .hidden 使用 !important；若 CSS 改掉此语义，本测试须同步更新。
        css = CSS_PATH.read_text(encoding="utf-8")
        match = re.search(r"\.hidden\s*\{([^}]*)\}", css)
        self.assertIsNotNone(match)
        assert match is not None
        self.assertIn("!important", match.group(1))


if __name__ == "__main__":
    unittest.main()
