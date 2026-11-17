"""``app.js`` 里停用代码的墓碑注释清理护栏。

``static/js/app.js`` 曾留下大量「已删除/已停用」banner 与
``// startContentPolling() // 已停用`` 一类注释；历史可用 ``git log`` 查，
但 ``stopContentPolling()`` 必须保留为 no-op，``closeInterface()`` 仍在调用。

锁住三条不变量：

1. ``startContentPolling`` 不得以 ``// xxx // 已停用`` 墓碑形式出现。
2. 不得连续出现 ≥3 行 ``// ===…`` 分隔符（旧 banner 特征）。
3. ``stopContentPolling`` 函数体仍在，且 ``closeInterface()`` 能调用它。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
APP_JS = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js" / "app.js"


def _read_source() -> str:
    assert APP_JS.is_file(), f"app.js 缺失: {APP_JS}"
    return APP_JS.read_text(encoding="utf-8")


class TestNoStartContentPollingDeadCommentMarkers(unittest.TestCase):
    """``startContentPolling`` 不应再以 ``// xxx // 已停用`` 的墓碑注释形式出现。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.source = _read_source()

    def test_no_disabled_comment_form(self) -> None:
        """禁止再次出现 ``// startContentPolling() // 已停用`` 这类死引用。"""
        # 解释性注释里至多出现一次函数名字面量。
        # 同一行 ``//`` + 函数名 + ``// 已停用`` 视为墓碑，应 fail。
        pattern = re.compile(
            r"//\s*startContentPolling\s*\(\s*\)\s*//\s*已停用",
        )
        match = pattern.search(self.source)
        self.assertIsNone(
            match,
            "禁止再出现 ``// startContentPolling() // 已停用`` 形式的墓碑注释——"
            "把它清理掉，靠 ``git log -S startContentPolling`` 取回历史；"
            "已停用语义由不调用本身就足够表达。",
        )

    def test_function_name_only_appears_in_explanatory_form(self) -> None:
        """``startContentPolling`` 在 ``app.js`` 全文至多出现 1 次。

        再次出现调用或定义意味着停用决策被推翻；须先改本测试再动源码。
        """
        occurrences = re.findall(r"startContentPolling", self.source)
        # 允许 ≤ 1 次，容忍解释性注释里提到名字
        self.assertLessEqual(
            len(occurrences),
            1,
            f"``startContentPolling`` 在 app.js 中出现 {len(occurrences)} 次；"
            "解释段落外至多保留 1 处提及。"
            f"如需新增，请同步更新本测试文档 (occurrences={occurrences[:5]})",
        )


class TestNoUpdatePageContentTombstone(unittest.TestCase):
    """``updatePageContent`` 同样禁止以墓碑注释形态留存。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.source = _read_source()

    def test_no_deleted_marker_comment(self) -> None:
        """禁止再出现 ``// updatePageContent() 已删除`` 这种墓碑形态。"""
        pattern = re.compile(
            r"//\s*updatePageContent\s*\(\s*\)\s*已删除",
        )
        self.assertIsNone(
            pattern.search(self.source),
            "禁止再出现 ``// updatePageContent() 已删除`` 形式的墓碑注释——"
            "已删除语义不需要在每次阅读时反复提醒读者；"
            "``git log -S updatePageContent`` 自带历史。",
        )

    def test_function_only_in_explanatory_form(self) -> None:
        """``updatePageContent`` 在 app.js 中至多出现 1 次。"""
        occurrences = re.findall(r"updatePageContent", self.source)
        self.assertLessEqual(
            len(occurrences),
            1,
            f"``updatePageContent`` 在 app.js 中出现 {len(occurrences)} 次；"
            "解释段落外至多保留 1 处提及",
        )


class TestNoLongBannerCommentRuns(unittest.TestCase):
    """``// =====...`` 分隔符行不能连续出现 ≥3 次（历史 banner 特征）。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.source = _read_source()

    def test_no_3plus_consecutive_banner_lines(self) -> None:
        """不得连续 3 行以上的 ``// =====...`` 分隔符（旧 banner 风格）。"""
        lines = self.source.splitlines()
        run = 0
        max_run = 0
        run_start_line = -1
        max_run_start = -1
        banner_re = re.compile(r"^\s*//\s*=+\s*$")
        for idx, line in enumerate(lines):
            if banner_re.match(line):
                if run == 0:
                    run_start_line = idx
                run += 1
                if run > max_run:
                    max_run = run
                    max_run_start = run_start_line
            else:
                run = 0
        self.assertLess(
            max_run,
            3,
            f"app.js 出现连续 {max_run} 行 ``// ====`` 分隔符 "
            f"(从第 {max_run_start + 1} 行开始)。"
            "这是旧 banner 墓碑注释的特征，应清理后压缩成 ≤ 5 行说明",
        )


class TestStopContentPollingStillExists(unittest.TestCase):
    """``stopContentPolling`` no-op 必须仍在。

    ``closeInterface()`` 仍会调用它；删本体会在关闭时抛 ``ReferenceError``。
    """

    @classmethod
    def setUpClass(cls) -> None:
        cls.source = _read_source()

    def test_function_definition_present(self) -> None:
        self.assertIn(
            "function stopContentPolling()",
            self.source,
            "``stopContentPolling`` 函数本体必须保留（即使是 no-op）——"
            "``closeInterface()`` 还在调用它；删除会引入 ReferenceError。",
        )

    def test_close_interface_still_calls_it(self) -> None:
        self.assertRegex(
            self.source,
            r"closeInterface[\s\S]*?stopContentPolling\s*\(\s*\)",
            "``closeInterface()`` 必须仍然调用 ``stopContentPolling()``；"
            "如果删除调用，请先确认没有任何用户路径还需要"
            "shut-down 信号，并同步更新本测试文档说明",
        )


if __name__ == "__main__":
    unittest.main()
