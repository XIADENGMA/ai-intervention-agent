"""``submitFeedback`` 的 finally 在 ``submit-btn`` 已不在 DOM 时不得解引用 null。

await 期间 empty state 或 SSE 重渲染可能移除按钮；finally 须 ``if (submitBtn)`` 再改属性。
否则 TypeError 会盖掉 catch 里的错误提示，甚至在提交已成功时仍显示失败。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

JS_PATH = (
    Path(__file__).resolve().parent.parent
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "app.js"
)


class TestSubmitFeedbackFinallyNullSafe(unittest.TestCase):
    """``submitFeedback`` finally 块的 null 检查。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.js = JS_PATH.read_text(encoding="utf-8")
        # 抓 submitFeedback 函数体（到下一个顶层 function 定义或注释段落）
        body_match = re.search(
            r"async\s+function\s+submitFeedback[\s\S]*?(?=\n// 关闭界面|\nasync\s+function\s+closeInterface\b)",
            cls.js,
        )
        cls.body = body_match.group(0) if body_match else ""
        assert cls.body, "找不到 async function submitFeedback 函数体"

    def test_finally_block_has_null_check_guard(self) -> None:
        """finally 块必须有 `if (submitBtn) { ... }` null check."""
        # 抓 finally 块（从 ``} finally {`` 到对应 ``}``）
        finally_match = re.search(
            r"\}\s*finally\s*\{([\s\S]*?)\n  \}\n\}",
            self.body,
        )
        self.assertIsNotNone(finally_match, "找不到 submitFeedback finally 块")
        assert finally_match is not None
        finally_body = finally_match.group(1)
        self.assertRegex(
            finally_body,
            r"if\s*\(\s*submitBtn\s*\)",
            "submitFeedback finally 块缺 if (submitBtn) null check "
            "—— submit-btn 在 await 边界期间可能从 DOM 移除（empty state / "
            "SSE 重渲染），裸调 .disabled / .innerHTML 会抛 TypeError "
            "污染整个 submit 流程",
        )

    def test_finally_does_not_naked_set_disabled(self) -> None:
        """finally 块不能在 null check 外裸写 `submitBtn.disabled = false`."""
        finally_match = re.search(
            r"\}\s*finally\s*\{([\s\S]*?)\n  \}\n\}",
            self.body,
        )
        assert finally_match is not None
        finally_body = finally_match.group(1)
        # 抓 finally 块内 if 块外的代码段（即 if 块之前）
        if_pos = finally_body.find("if (submitBtn)")
        self.assertGreater(
            if_pos,
            0,
            "if (submitBtn) 必须出现于 finally body",
        )
        pre_if = finally_body[:if_pos]
        self.assertNotIn(
            "submitBtn.disabled = false",
            pre_if,
            "finally 块在 if (submitBtn) null check 之外不能裸写 "
            "submitBtn.disabled = false（裸调会抛 TypeError 当 submit-btn "
            "已从 DOM 移除）",
        )

    def test_finally_does_not_naked_set_innerHTML(self) -> None:
        """finally 块不能在 null check 外裸写 `submitBtn.innerHTML = ...`."""
        finally_match = re.search(
            r"\}\s*finally\s*\{([\s\S]*?)\n  \}\n\}",
            self.body,
        )
        assert finally_match is not None
        finally_body = finally_match.group(1)
        if_pos = finally_body.find("if (submitBtn)")
        pre_if = finally_body[:if_pos]
        self.assertNotIn(
            "submitBtn.innerHTML",
            pre_if,
            "finally 块在 if (submitBtn) null check 之外不能裸写 "
            "submitBtn.innerHTML（裸调会抛 TypeError 当 submit-btn 已从 "
            "DOM 移除）",
        )


if __name__ == "__main__":
    unittest.main()
