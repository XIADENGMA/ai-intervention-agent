"""项目根 ``*.py`` 必须在 ``generate_docs.py`` 里登记为文档化或显式忽略。

``MODULES_TO_DOCUMENT`` 与 ``IGNORED_MODULES`` 互斥，并集等于项目根 ``*.py``（不含子目录与 ``__init__.py``）。
检查 ``generate_index`` 仍调用 ``_assert_top_level_modules_classified``，以及 ``IGNORED_MODULES``
条目旁有 ``TODO`` 注释。
"""

from __future__ import annotations

import inspect
import sys
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[1]
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from scripts import generate_docs as gd


class TestTopLevelModuleClassification(unittest.TestCase):
    def test_invariant_passes_today(self) -> None:
        """生产仓库当前必须满足分类不变量；否则 generate_docs.py 会 SystemExit。"""
        gd._assert_top_level_modules_classified()

    def test_classification_sets_disjoint(self) -> None:
        """``MODULES_TO_DOCUMENT`` 与 ``IGNORED_MODULES`` 必须互斥；
        一个模块同时被宣告"文档化"和"忽略"是矛盾。"""
        declared = set(gd.MODULES_TO_DOCUMENT)
        ignored = set(gd.IGNORED_MODULES)
        overlap = declared & ignored
        self.assertEqual(
            overlap,
            set(),
            f"MODULES_TO_DOCUMENT 与 IGNORED_MODULES 重叠：{sorted(overlap)}",
        )

    def test_classification_covers_all_top_level_modules(self) -> None:
        """两个集合的并必须等于项目根 ``*.py``；没有未分类、没有过期条目。"""
        actual = gd._enumerate_top_level_python_modules()
        classified = set(gd.MODULES_TO_DOCUMENT) | set(gd.IGNORED_MODULES)
        unclassified = actual - classified
        stale = classified - actual
        self.assertEqual(
            unclassified,
            set(),
            "项目根存在未分类的 .py 模块（应在 MODULES_TO_DOCUMENT 或 "
            f"IGNORED_MODULES 显式登记）：{sorted(unclassified)}",
        )
        self.assertEqual(
            stale,
            set(),
            "MODULES_TO_DOCUMENT / IGNORED_MODULES 列了不存在的文件（"
            f"过期条目，应从 scripts/generate_docs.py 删除）：{sorted(stale)}",
        )

    def test_invariant_is_called_from_generate_index(self) -> None:
        """``generate_index`` 源码必须调用 ``_assert_top_level_modules_classified()``。"""
        source = inspect.getsource(gd.generate_index)
        self.assertIn(
            "_assert_top_level_modules_classified()",
            source,
            "generate_index() 必须调用 _assert_top_level_modules_classified()；"
            "否则新加未分类模块时不变量不会触发。",
        )

    def test_ignored_modules_have_todo_marker(self) -> None:
        """``IGNORED_MODULES`` 里每个模块在源文件中紧邻上方一行须含 ``TODO``。空集时跳过。"""
        if not gd.IGNORED_MODULES:
            return
        gd_file = gd.__file__
        assert gd_file is not None, "scripts/generate_docs 模块缺少 __file__"
        source = Path(gd_file).read_text(encoding="utf-8")
        start_marker = "IGNORED_MODULES = frozenset({"
        end_marker = "})\n"
        start = source.find(start_marker)
        self.assertNotEqual(
            start,
            -1,
            "未找到 IGNORED_MODULES = frozenset({...}) 定义",
        )
        end = source.find(end_marker, start)
        self.assertNotEqual(end, -1, "未找到 IGNORED_MODULES 结束标记")
        block = source[start:end]
        for module in gd.IGNORED_MODULES:
            quoted = f'"{module}"'
            module_pos = block.find(quoted)
            self.assertNotEqual(
                module_pos,
                -1,
                f"IGNORED_MODULES 块中找不到 {quoted}",
            )
            preceding = block[:module_pos]
            last_newline = preceding.rfind("\n")
            line_after_last_newline = preceding[last_newline + 1 :]
            self.assertEqual(
                line_after_last_newline.strip(),
                "",
                f"{quoted} 不在自己的一行（破坏 TODO 注释定位规则）",
            )
            preceding_lines = preceding.rstrip().split("\n")
            comment_line = preceding_lines[-1] if preceding_lines else ""
            self.assertIn(
                "TODO",
                comment_line,
                f"IGNORED_MODULES 中的 {quoted} 上方缺少 TODO 注释。"
                "请添加 ``# TODO(...)`` 说明为什么暂不文档化，避免悄悄"
                "积累永久 ignored 条目。",
            )


if __name__ == "__main__":
    unittest.main()
