"""``/api/tasks/<task_id>/`` POST 路由的幂等性须在 docstring 与测试中显式分类。

Glass 模式下重复请求常见：freeze/close/activate 须幂等（409、short-circuit 等），
extend/submit 每次有副作用须标注非幂等。

三层检查：白/黑名单 docstring 关键词；``task.py`` 中每个 POST handler 归入其一；
``task_queue`` 的 ``already_frozen`` 等与 endpoint 文档一致。名单常量定义在本文件。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
TASK_PY = REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui_routes" / "task.py"


# 幂等白/黑名单常量（须在测试文件维护，避免只改源码）

# 幂等白名单：这些 endpoint 的 docstring 必须显式声明幂等语义
_IDEMPOTENT_ENDPOINTS_WHITELIST: tuple[str, ...] = (
    "freeze_task_deadline",  # POST /api/tasks/<id>/freeze
    "close_task",  # POST /api/tasks/<id>/close
    "activate_task",  # POST /api/tasks/<id>/activate
)

# 非幂等黑名单：这些 endpoint 的 docstring 必须不含幂等关键词
_NON_IDEMPOTENT_ENDPOINTS_BLACKLIST: tuple[str, ...] = (
    "extend_task_deadline",  # POST /api/tasks/<id>/extend
    "submit_task_feedback",  # POST /api/tasks/<id>/submit
)

# 幂等语义关键词：任一关键词出现即认为函数 docstring 声明了幂等性
_IDEMPOTENCY_KEYWORDS = (
    "idempotent",
    "幂等",
    "409",  # HTTP 409 Conflict: 重复操作的标准信号
    "skipped",  # close: skipped=True for COMPLETED
    "短路",  # close docstring: "short-circuit"
    "short-circuit",  # close docstring
)


def _read(p: Path) -> str:
    return p.read_text(encoding="utf-8")


def _extract_function_docstring(src: str, func_name: str) -> str:
    """从 source 中提取 ``def <func_name>(`` 起到下一个 ``def`` 或文件末尾的代码，
    再从其中抽出第一个 docstring（三引号块）。
    """
    pattern = re.compile(
        rf"def\s+{re.escape(func_name)}\s*\([^)]*\)[^:]*:[\s\S]*?(?=\n    def\s|\n    @|\nclass\s|\Z)"
    )
    m = pattern.search(src)
    if not m:
        return ""
    body = m.group(0)
    docstring_m = re.search(r'"""([\s\S]*?)"""', body)
    if docstring_m:
        return docstring_m.group(1)
    return ""


# Layer 1: docstring 白/黑名单


class TestIdempotentEndpointsHaveExplicitDocstring(unittest.TestCase):
    """白名单 endpoint 的 docstring 必须含幂等关键词。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.src = _read(TASK_PY)

    def test_each_idempotent_endpoint_declares_idempotency(self) -> None:
        """白名单 endpoint 的 docstring 须含至少一个幂等关键词。"""
        for func_name in _IDEMPOTENT_ENDPOINTS_WHITELIST:
            with self.subTest(endpoint=func_name):
                doc = _extract_function_docstring(self.src, func_name)
                self.assertTrue(
                    doc,
                    f"未找到 {func_name} 的 docstring (函数缺失或缺 docstring)",
                )
                doc_lower = doc.lower()
                matched = [k for k in _IDEMPOTENCY_KEYWORDS if k.lower() in doc_lower]
                self.assertTrue(
                    matched,
                    f"幂等 endpoint ``{func_name}`` 的 docstring 必须含至少一个"
                    f"幂等关键词 {_IDEMPOTENCY_KEYWORDS}, 实际无匹配",
                )


class TestNonIdempotentEndpointsLackIdempotencyKeyword(unittest.TestCase):
    """黑名单 endpoint 的 docstring 必须不含幂等关键词（反向断言）。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.src = _read(TASK_PY)

    def test_each_non_idempotent_endpoint_lacks_idempotency_keyword(self) -> None:
        """黑名单 endpoint 的 docstring 不得含 ``idempotent`` / ``幂等`` / ``短路`` / ``short-circuit``。"""
        strict_idempotency_signals = ("idempotent", "幂等", "短路", "short-circuit")
        for func_name in _NON_IDEMPOTENT_ENDPOINTS_BLACKLIST:
            with self.subTest(endpoint=func_name):
                doc = _extract_function_docstring(self.src, func_name)
                self.assertTrue(
                    doc,
                    f"未找到 {func_name} 的 docstring",
                )
                doc_lower = doc.lower()
                matched = [
                    k for k in strict_idempotency_signals if k.lower() in doc_lower
                ]
                self.assertFalse(
                    matched,
                    f"反向：非幂等 endpoint ``{func_name}`` 的 docstring "
                    f"出现了幂等关键词 {matched}, 这违反设计意图 (此 endpoint 每次调用都有副作用)",
                )


# Layer 2: 未分类 POST endpoint 守卫


class TestAllTaskIdEndpointsCoveredByContract(unittest.TestCase):
    """全 task.py 中所有 ``/api/tasks/<task_id>/`` POST endpoint 必须在白名单或黑名单中。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.src = _read(TASK_PY)

    def test_no_unclassified_task_id_post_endpoints(self) -> None:
        """每个 ``/api/tasks/<task_id>/`` POST handler 必须在白名单或黑名单中。"""
        # 找出所有 @self.app.route("/api/tasks/<task_id>/<action>", methods=["POST"])
        route_pattern = re.compile(
            r"""@self\.app\.route\(\s*['"]/api/tasks/<task_id>/[^'"]+['"]"""
            r"""[\s\S]*?methods=\[\s*['"]POST['"]\s*\][\s\S]*?\n\s*"""
            r"""(?:@[^\n]+\n\s*)*def\s+(\w+)\s*\("""
        )
        all_handlers = set(route_pattern.findall(self.src))

        whitelist = set(_IDEMPOTENT_ENDPOINTS_WHITELIST)
        blacklist = set(_NON_IDEMPOTENT_ENDPOINTS_BLACKLIST)
        classified = whitelist | blacklist

        unclassified = all_handlers - classified
        self.assertFalse(
            unclassified,
            f"future-guard: 发现新的 /api/tasks/<task_id>/ POST handler 未分类："
            f"{unclassified}\n"
            f"必须把它加到 tests/test_feat_idempotent_endpoint_contract_r313.py 的 "
            f"_IDEMPOTENT_ENDPOINTS_WHITELIST 或 _NON_IDEMPOTENT_ENDPOINTS_BLACKLIST.\n"
            f"分类时请在 endpoint docstring 明确标注幂等性设计 (含 'idempotent' / "
            f"'幂等' / '409' / 'skipped' 关键词) 或反向显示非幂等副作用.",
        )

    def test_whitelist_handlers_actually_exist(self) -> None:
        """白名单里的 handler 名必须在 ``task.py`` 中存在。"""
        for func_name in _IDEMPOTENT_ENDPOINTS_WHITELIST:
            with self.subTest(endpoint=func_name):
                self.assertRegex(
                    self.src,
                    rf"\bdef\s+{re.escape(func_name)}\s*\(",
                    f"白名单中的 {func_name} 在 task.py 中找不到 (可能被重命名)",
                )

    def test_blacklist_handlers_actually_exist(self) -> None:
        """黑名单里的 handler 名必须在 ``task.py`` 中存在。"""
        for func_name in _NON_IDEMPOTENT_ENDPOINTS_BLACKLIST:
            with self.subTest(endpoint=func_name):
                self.assertRegex(
                    self.src,
                    rf"\bdef\s+{re.escape(func_name)}\s*\(",
                    f"黑名单中的 {func_name} 在 task.py 中找不到",
                )

    def test_total_classified_endpoints_baseline(self) -> None:
        """白名单与黑名单合计应为 5 个 endpoint（新增时须更新常量）。"""
        total = len(_IDEMPOTENT_ENDPOINTS_WHITELIST) + len(
            _NON_IDEMPOTENT_ENDPOINTS_BLACKLIST
        )
        self.assertEqual(
            total,
            5,
            f"baseline: 白名单(3) + 黑名单(2) = 5 endpoints, 当前 {total}",
        )


# Layer 3: task_queue 与 endpoint 对齐


class TestImplementationLayerIdempotencyContract(unittest.TestCase):
    """task_queue 实现层方法名 / 错误码与 endpoint 幂等性 contract 对齐。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.task_py = _read(TASK_PY)
        cls.task_queue_py = _read(
            REPO_ROOT / "src" / "ai_intervention_agent" / "task_queue.py"
        )

    def test_freeze_implementation_returns_already_frozen_signal(self) -> None:
        """``task_queue`` freeze path must expose an ``already_frozen`` signal for repeat calls。"""
        self.assertIn(
            "already_frozen",
            self.task_queue_py,
            "freeze 实现必须有 'already_frozen' 错误码 (第二次调用 No-Op 信号)",
        )

    def test_freeze_endpoint_uses_409_for_already_frozen(self) -> None:
        """``freeze_task_deadline`` docstring must mention HTTP 409 and ``already_frozen``。"""
        # 提取 endpoint 函数体
        endpoint_body = _extract_function_docstring(
            self.task_py, "freeze_task_deadline"
        )
        # docstring 必须显式记录 409 + already_frozen
        self.assertIn(
            "409",
            endpoint_body,
            "freeze_task_deadline endpoint docstring 必须文档 409 状态码",
        )
        self.assertIn(
            "already_frozen",
            endpoint_body,
            "freeze_task_deadline endpoint docstring 必须提及 already_frozen 错误码",
        )

    def test_close_endpoint_handles_completed_short_circuit(self) -> None:
        """``close_task`` docstring must document COMPLETED short-circuit / skipped path。"""
        doc = _extract_function_docstring(self.task_py, "close_task")
        self.assertTrue(
            "short-circuit" in doc.lower() or "短路" in doc or "skipped" in doc.lower(),
            "close_task docstring 必须显式记录 COMPLETED short-circuit 行为",
        )


if __name__ == "__main__":
    unittest.main()
