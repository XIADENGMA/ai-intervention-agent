"""``/api/get-*`` GET 端点 docstring 须声明 HTTP safe 与 idempotent（RFC 7231 §4.2.1、§4.2.2）。

与 ``/api/tasks/<task_id>/*`` POST、``/api/system/*`` POST 的白名单 contract 同类：GET 在语义上
通常 safe，但实现里可能写缓存、改 session 或消耗配额，没有 docstring 时维护者看不到约束。

三层检查：

1. 白名单函数存在；
2. docstring 含 safe / idempotent 或同义关键词；
3. 源码里每个 ``/api/get-*`` GET 都在白名单，新增必须先入表并写 docstring。
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SRC = REPO_ROOT / "src"
if str(SRC) not in sys.path:
    sys.path.insert(0, str(SRC))

_NOTIFICATION_PY = SRC / "ai_intervention_agent" / "web_ui_routes" / "notification.py"


_IDEMPOTENT_GET_ENDPOINTS_WHITELIST = (
    "get_notification_config",
    "get_feedback_prompts_api",
)
"""``/api/get-*`` GET endpoints 须显式声明 safe + idempotent。"""


_GET_IDEMPOTENCY_KEYWORDS = (
    "idempotent",
    "safe",
    "幂等",
    "RFC 7231",
    "rfc 7231",
    "只读",
    "可安全",
    "不写磁盘",
    "重复调用",
)


def _extract_function_docstring(file_text: str, func_name: str) -> str | None:
    """从 Python 源码文本里抽取指定函数的 docstring。"""
    pattern = (
        rf"def\s+{re.escape(func_name)}\s*\([^)]*\)\s*"
        r"(?:->\s*[^:]+)?:\s*\n"
        r"\s*(?:r|u|b|rb|br|f|rf|fr)?(?P<quote>[\"']{3})"
        r"(?P<body>.*?)(?P=quote)"
    )
    m = re.search(pattern, file_text, re.DOTALL)
    if not m:
        return None
    return m.group("body")


class TestGetEndpointFunctionsExist:
    """Layer 1：白名单里的 GET 处理函数存在。"""

    def test_notification_py_exists(self):
        assert _NOTIFICATION_PY.is_file()

    def test_all_target_endpoints_exist(self, subtests):
        text = _NOTIFICATION_PY.read_text(encoding="utf-8")
        for func_name in _IDEMPOTENT_GET_ENDPOINTS_WHITELIST:
            with subtests.test(func=func_name):
                found = re.search(rf"def\s+{re.escape(func_name)}\s*\(", text)
                assert found, (
                    f"anchor missing: function `{func_name}` not found "
                    f"in notification.py"
                )


class TestIdempotentGetEndpointsDeclareIdempotency:
    """Layer 2：每个白名单 GET 的 docstring 声明 safe + idempotent。"""

    def test_idempotent_get_declares_safe_and_idempotent(self, subtests):
        text = _NOTIFICATION_PY.read_text(encoding="utf-8")
        for func_name in _IDEMPOTENT_GET_ENDPOINTS_WHITELIST:
            with subtests.test(func=func_name):
                doc = _extract_function_docstring(text, func_name)
                assert doc, (
                    f"cannot extract docstring for `{func_name}` "
                    f"(white-list idempotent GET endpoint)"
                )
                doc_lower = doc.lower()
                hits = [
                    kw for kw in _GET_IDEMPOTENCY_KEYWORDS if kw.lower() in doc_lower
                ]
                assert hits, (
                    f"GET endpoint `{func_name}` docstring must "
                    f"explicitly declare safe + idempotent semantics via "
                    f"one of {_GET_IDEMPOTENCY_KEYWORDS}. Found none. "
                    f"Doc preview: {doc[:200]!r}"
                )

    def test_idempotent_get_mentions_no_side_effects(self, subtests):
        """docstring 应提到无副作用或只读类关键词（RFC 7231 §4.2.1）。"""
        text = _NOTIFICATION_PY.read_text(encoding="utf-8")
        side_effect_keywords = (
            "no side",
            "side-effect",
            "无副作用",
            "无 side",
            "0 影响",
            "无影响",
            "side effect",
            "0 影响",
            "不改变",
            "只读",
            "不写磁盘",
        )
        for func_name in _IDEMPOTENT_GET_ENDPOINTS_WHITELIST:
            with subtests.test(func=func_name):
                doc = _extract_function_docstring(text, func_name)
                assert doc
                doc_lower = doc.lower()
                hits = sum(1 for kw in side_effect_keywords if kw.lower() in doc_lower)
                assert hits >= 1, (
                    f"GET endpoint `{func_name}` docstring should "
                    f"mention safe / no-side-effect explicitly (one of "
                    f"{side_effect_keywords})"
                )


class TestGetEndpointsFutureGuard:
    """Layer 3：每个 ``/api/get-*`` GET 必须在白名单；未分类即失败。"""

    def _enumerate_get_dash_endpoints(self) -> list[str]:
        """枚举 ``/api/get-*`` GET 端点的 Python 函数名。"""
        endpoints: list[str] = []
        # 当前只有 notification.py 含 /api/get-* 路由，但 future-guard
        # 应能识别其他 module
        for routes_module in (_NOTIFICATION_PY,):
            text = routes_module.read_text(encoding="utf-8")
            route_pattern = re.compile(
                r"@self\.app\.route\(\s*[\"']/api/get-[^\"']*[\"']\s*,"
                r"[^)]*methods=\[[^\]]*[\"']GET[\"'][^\]]*\]"
                r"[^)]*\)\s*\n"
                r"(?:\s*@[^\n]+\n)*"  # 任意装饰器（limiter 等）
                r"\s*def\s+(\w+)\s*\(",
                re.MULTILINE,
            )
            endpoints.extend(route_pattern.findall(text))
        return endpoints

    def test_at_least_2_get_dash_endpoints_found(self):
        endpoints = self._enumerate_get_dash_endpoints()
        assert len(endpoints) >= 2, (
            f"anchor: expected at least 2 /api/get-* GET endpoints, "
            f"found {len(endpoints)}: {endpoints}. If you removed an "
            f"endpoint, update _IDEMPOTENT_GET_ENDPOINTS_WHITELIST."
        )

    def test_every_get_dash_endpoint_classified(self, subtests):
        endpoints = self._enumerate_get_dash_endpoints()
        classified = set(_IDEMPOTENT_GET_ENDPOINTS_WHITELIST)
        for ep in endpoints:
            with subtests.test(endpoint=ep):
                assert ep in classified, (
                    f"future-guard: NEW /api/get-* GET endpoint "
                    f"`{ep}` is NOT classified. You must:\n"
                    f"  1. Confirm it's truly safe + idempotent (RFC 7231 "
                    f"§4.2.1 + §4.2.2)\n"
                    f"  2. Add to _IDEMPOTENT_GET_ENDPOINTS_WHITELIST in "
                    f"test_feat_get_endpoint_idempotency_r322.py\n"
                    f"  3. Document the semantics in `{ep}` docstring with "
                    f"safe / idempotent / RFC 7231 keywords"
                )
