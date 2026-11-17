"""``_wireCustomSoundControls`` 重复调用不得累积 event listener。

``init()`` 与 ``resetSettings()`` 都会进入该函数；未 guarded 时每次 reset
再绑一遍 listener，playSound 等会按 N+1 次触发。

修复：``fileInput.dataset.aiiaWired`` 标记首次绑定；之后只跑 ``refresh()``。
listener 须在 guard 内；``refresh()`` 在 guard 外。

无这些静态约束时，抽函数式 refactor 容易删掉 guard 而现有单测（stub
notificationManager）不会覆盖 reset 重入路径。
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
    / "settings-manager.js"
)


class TestWireCustomSoundControlsLeakFix(unittest.TestCase):
    """``_wireCustomSoundControls`` listener 不得累积。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.js = JS_PATH.read_text(encoding="utf-8")
        # 抓 _wireCustomSoundControls 函数体（到下一个顶级方法 ``  _``
        # 或 ``  ====`` 注释区分）
        body_match = re.search(
            r"_wireCustomSoundControls\s*\(\s*\)\s*\{[\s\S]*?(?=\n  // ====|\n  [a-zA-Z_]+\s*\()",
            cls.js,
        )
        cls.body = body_match.group(0) if body_match else ""
        assert cls.body, "找不到 _wireCustomSoundControls 函数体"

    def test_function_uses_dataset_aiia_wired_guard(self) -> None:
        """3 个 listener 绑定必须被 ``if (!fileInput.dataset.aiiaWired)`` 包裹."""
        self.assertRegex(
            self.body,
            r"if\s*\(\s*!\s*fileInput\.dataset\.aiiaWired\s*\)",
            "leak 修复缺失：listener 绑定必须用 dataset.aiiaWired guard"
            "（init + resetSettings 双调用点会导致 listener 第 2 次绑定 → "
            "testBtn 点击播 N+1 次 audio）",
        )

    def test_guard_marks_aiia_wired_with_1(self) -> None:
        """guard 开头必须 ``dataset.aiiaWired = "1"`` 写标记，否则 guard 永远
        true → listener 仍然每次 reset 都绑."""
        self.assertRegex(
            self.body,
            r'fileInput\.dataset\.aiiaWired\s*=\s*"1"',
            "guard 缺标记写入：必须 fileInput.dataset.aiiaWired = '1'",
        )

    def test_all_three_listeners_inside_guard(self) -> None:
        """fileInput.change / testBtn.click / clearBtn.click 三个 listener
        必须都在 guard 内。"""
        # 切出 guard 块（从 ``if (!fileInput.dataset.aiiaWired) {`` 到对应 ``}``）
        guard_match = re.search(
            r"if\s*\(\s*!\s*fileInput\.dataset\.aiiaWired\s*\)\s*\{([\s\S]*?)\n    \}",
            self.body,
        )
        self.assertIsNotNone(guard_match, "找不到 guard 块匹配")
        assert guard_match is not None
        guard_body = guard_match.group(1)
        self.assertIn(
            'fileInput.addEventListener("change"',
            guard_body,
            "fileInput.change listener 必须在 guard 内",
        )
        self.assertIn(
            'testBtn.addEventListener("click"',
            guard_body,
            "testBtn.click listener 必须在 guard 内",
        )
        self.assertIn(
            'clearBtn.addEventListener("click"',
            guard_body,
            "clearBtn.click listener 必须在 guard 内",
        )

    def test_refresh_call_outside_guard(self) -> None:
        """``refresh()`` 必须在 guard 外（最后无条件调一次），不然 reset 后
        UI 状态不刷新就是死的（reset 的整个目的是更新 status / disabled）."""
        # 抓 guard 结束后到函数结束的尾段
        tail_match = re.search(
            r"\n    \}\n\n(    refresh\(\);)",
            self.body,
        )
        self.assertIsNotNone(
            tail_match,
            "refresh() 必须在 guard 块结束后无条件调用 —— "
            "否则 reset 不更新 status / disabled 状态",
        )

    def test_dataset_guard_pattern_aligned_with_the_image_modal(self) -> None:
        """dataset guard 须用 ``aiia*`` 前缀（与 image-modal 的 ``aiiaInited`` 一致）。"""
        self.assertRegex(
            self.body,
            r"\.dataset\.aiia[A-Z]\w+",
            "dataset guard 命名应在 aiia* namespace（与 image-modal 的 aiiaInited 一致）",
        )


if __name__ == "__main__":
    unittest.main()
