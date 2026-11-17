"""``_FETCH_RETRY_BACKOFF_S`` 的值、类型和消费者。

``server_feedback.py`` 里的 ``_FETCH_RETRY_BACKOFF_S = (0.0, 0.1, 0.25, 0.5, 1.0)``
是读取任务结果时的重试间隔。每一项对应一类网络抖动（DNS、TLS、网格切换、
蜂窝 handoff）。本测试锁住：

- 常量是模块级、带下划线前缀、类型为 ``tuple[float, ...]``（不可变，防止测试间互相污染）；
- 值恰好是 5 项 ``(0.0, 0.1, 0.25, 0.5, 1.0)``，总等待 1.85 秒；
- 某个函数确实用 ``enumerate`` 遍历它（不是死代码）。

改值前先想清楚：指数退避会错过 TCP RST 后的立即重试，超过 2 秒的重试多半遇到的是真故障。
"""

from __future__ import annotations

import ast
import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SRC_PY = REPO_ROOT / "src" / "ai_intervention_agent" / "server_feedback.py"


def _read(p: Path) -> str:
    return p.read_text(encoding="utf-8")


class _ConsumerFinder(ast.NodeVisitor):
    """The innermost function that loops over ``_FETCH_RETRY_BACKOFF_S`` with ``enumerate``."""

    def __init__(self) -> None:
        self.stack: list[str] = []
        self.found: list[str] = []

    def _function(self, node: ast.FunctionDef | ast.AsyncFunctionDef) -> None:
        self.stack.append(node.name)
        self.generic_visit(node)
        self.stack.pop()

    visit_FunctionDef = _function
    visit_AsyncFunctionDef = _function

    def visit_Call(self, node: ast.Call) -> None:
        if (
            isinstance(node.func, ast.Name)
            and node.func.id == "enumerate"
            and node.args
            and isinstance(node.args[0], ast.Name)
            and node.args[0].id == "_FETCH_RETRY_BACKOFF_S"
            and self.stack
        ):
            self.found.append(self.stack[-1])
        self.generic_visit(node)


def _backoff_consumers(source: str) -> list[str]:
    finder = _ConsumerFinder()
    finder.visit(ast.parse(source))
    return finder.found


EXPECTED_BACKOFF_VALUES = (0.0, 0.1, 0.25, 0.5, 1.0)
EXPECTED_RETRY_COUNT = 5
EXPECTED_TOTAL_WAIT_S = 1.85  # 0 + 0.1 + 0.25 + 0.5 + 1.0


class TestFetchRetryBackoffConstant(unittest.TestCase):
    """代码里的 ``_FETCH_RETRY_BACKOFF_S`` 必须是固定的 5 元组。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.src = _read(SRC_PY)

    def _literal(self) -> tuple[float, ...]:
        m = re.search(r"_FETCH_RETRY_BACKOFF_S[^=]*=\s*\(([^)]+)\)", self.src)
        self.assertIsNotNone(m, "未找到 _FETCH_RETRY_BACKOFF_S = (...) 字面量")
        assert m is not None
        return tuple(float(s.strip()) for s in m.group(1).split(",") if s.strip())

    def test_constant_name_is_module_level_underscore_prefix(self) -> None:
        """常量是模块级、下划线前缀的私有名字。"""
        # MULTILINE 让 ^ 匹配每行行首，而不只是整个字符串的开头
        m = re.search(r"^_FETCH_RETRY_BACKOFF_S\s*:", self.src, re.MULTILINE)
        self.assertIsNotNone(m, "必须有模块级 _FETCH_RETRY_BACKOFF_S 注解")

    def test_constant_is_tuple_type_annotated(self) -> None:
        """类型是 ``tuple[float, ...]``：不可变，防止 monkey-patch 污染其它测试。"""
        m = re.search(
            r"_FETCH_RETRY_BACKOFF_S\s*:\s*tuple\[float,\s*\.\.\.\]\s*=", self.src
        )
        self.assertIsNotNone(
            m, "_FETCH_RETRY_BACKOFF_S 必须标注为 tuple[float, ...]，不能用 list"
        )

    def test_constant_value_matches_expected_5_tuple(self) -> None:
        """字面量恰好是 (0.0, 0.1, 0.25, 0.5, 1.0)。"""
        self.assertEqual(
            self._literal(),
            EXPECTED_BACKOFF_VALUES,
            f"backoff 字面量必须是 {EXPECTED_BACKOFF_VALUES}",
        )

    def test_exactly_5_elements(self) -> None:
        """元素恰好 5 个。"""
        self.assertEqual(len(self._literal()), EXPECTED_RETRY_COUNT)

    def test_constant_is_actually_used_by_consumer(self) -> None:
        """常量被某个函数实际消费；消费者由 AST 找出，不写死在文本里。

        调用方是 ``wait_for_task_completion`` 里的 ``_settle_unanswered_task``：
        它先重试 ``_fetch_result``，仍没有结果才调用 ``_close_orphan_task_best_effort``。
        """
        self.assertEqual(
            _backoff_consumers(self.src),
            ["_settle_unanswered_task"],
            "_FETCH_RETRY_BACKOFF_S 必须被 enumerate 遍历，而且只被 "
            "_settle_unanswered_task 消费；换了消费者要同步改这里",
        )

    def test_total_wait_time_matches_decision(self) -> None:
        """元素之和是 1.85 秒。"""
        self.assertAlmostEqual(
            sum(self._literal()),
            EXPECTED_TOTAL_WAIT_S,
            places=2,
            msg=f"总等待 {sum(self._literal())} 与 {EXPECTED_TOTAL_WAIT_S}s 不一致",
        )


if __name__ == "__main__":
    unittest.main()
