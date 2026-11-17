"""``/api/system/*`` POST 路由的幂等性须在 docstring 与测试中显式分类。

白名单（幂等）：``system_log_level_post`` 等对重复调用应收敛。
黑名单（非幂等）：``system_notifications_test``、``open_config_file``、
``rotate_api_token`` 等须在 docstring 写明副作用并警告勿盲目重试。

与 ``/api/tasks/<task_id>/`` 的同类守卫分开：运维脚本更易写重试循环。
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
_SYSTEM_PY = SRC / "ai_intervention_agent" / "web_ui_routes" / "system.py"


_IDEMPOTENT_SYSTEM_ENDPOINTS_WHITELIST = (
    "system_log_level_post",
    # 重复 dismiss 应收敛配置，已 dismiss 时不必重复写盘
    "ios_a2hs_dismiss",
)
"""幂等 ``/api/system/*`` POST 端点：docstring 须声明幂等性。"""

_NON_IDEMPOTENT_SYSTEM_ENDPOINTS_BLACKLIST = (
    "system_notifications_test",
    "open_config_file",
    "rotate_api_token",
)
"""非幂等 ``/api/system/*`` POST 端点：docstring 须声明非幂等
与客户端勿重试警告。"""

_IDEMPOTENCY_KEYWORDS = (
    "幂等",
    "idempotent",
    "收敛",
    "短路",
    "short-circuit",
)
_NON_IDEMPOTENCY_KEYWORDS = (
    "不幂等",
    "non-idempotent",
    "non idempotent",
    "non-pure",
    "禁止重试",
    "不要重试",
    "不要自动重试",
    "不能重试",
    "绝对不能",
    "严禁",
    "no retry",
    "do not retry",
)


def _extract_function_docstring(file_text: str, func_name: str) -> str | None:
    """从 Python 源码文本里抽取指定函数的 docstring（允许 leading newlines）。"""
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


class TestSystemEndpointFunctionsExist:
    """Layer 1: 4 个目标函数都必须存在于源码 (anchor verification)。"""

    def test_notification_py_exists(self):
        assert _NOTIFICATION_PY.is_file()

    def test_system_py_exists(self):
        assert _SYSTEM_PY.is_file()

    def test_all_4_target_endpoints_exist(self, subtests):
        notif_text = _NOTIFICATION_PY.read_text(encoding="utf-8")
        sys_text = _SYSTEM_PY.read_text(encoding="utf-8")
        all_funcs = (
            _IDEMPOTENT_SYSTEM_ENDPOINTS_WHITELIST
            + _NON_IDEMPOTENT_SYSTEM_ENDPOINTS_BLACKLIST
        )
        for func_name in all_funcs:
            with subtests.test(func=func_name):
                # function 必须在 notification.py 或 system.py 至少一个里出现
                found = re.search(
                    rf"def\s+{re.escape(func_name)}\s*\(", notif_text
                ) or re.search(rf"def\s+{re.escape(func_name)}\s*\(", sys_text)
                assert found, (
                    f"anchor missing: function `{func_name}` not found "
                    "in notification.py or system.py"
                )


class TestIdempotentSystemEndpointsDeclareIdempotency:
    """Layer 2（白名单）：幂等 ``/api/system/*`` endpoints docstring 必须显式
    声明 "幂等"。"""

    def _load_file_text_for(self, func_name: str) -> str:
        if func_name == "system_notifications_test":
            return _NOTIFICATION_PY.read_text(encoding="utf-8")
        return _SYSTEM_PY.read_text(encoding="utf-8")

    def test_idempotent_endpoint_declares_idempotency(self, subtests):
        for func_name in _IDEMPOTENT_SYSTEM_ENDPOINTS_WHITELIST:
            with subtests.test(func=func_name):
                file_text = self._load_file_text_for(func_name)
                doc = _extract_function_docstring(file_text, func_name)
                assert doc, (
                    f"cannot extract docstring for `{func_name}` "
                    f"(white-list idempotent endpoint)"
                )
                doc_lower = doc.lower()
                hits = [kw for kw in _IDEMPOTENCY_KEYWORDS if kw.lower() in doc_lower]
                assert hits, (
                    f"idempotent endpoint `{func_name}` docstring must "
                    f"explicitly declare idempotency via one of "
                    f"{_IDEMPOTENCY_KEYWORDS}. Found none. Doc preview: "
                    f"{doc[:200]!r}"
                )


class TestNonIdempotentSystemEndpointsDeclareNonIdempotency:
    """Layer 2（黑名单）：非幂等 ``/api/system/*`` endpoints docstring 必须
    显式声明 "不幂等" + 不要重试警告。"""

    def _load_file_text_for(self, func_name: str) -> str:
        if func_name == "system_notifications_test":
            return _NOTIFICATION_PY.read_text(encoding="utf-8")
        return _SYSTEM_PY.read_text(encoding="utf-8")

    def test_non_idempotent_endpoint_declares_non_idempotency(self, subtests):
        for func_name in _NON_IDEMPOTENT_SYSTEM_ENDPOINTS_BLACKLIST:
            with subtests.test(func=func_name):
                file_text = self._load_file_text_for(func_name)
                doc = _extract_function_docstring(file_text, func_name)
                assert doc, (
                    f"cannot extract docstring for `{func_name}` "
                    f"(black-list non-idempotent endpoint)"
                )
                doc_lower = doc.lower()
                hits = [
                    kw for kw in _NON_IDEMPOTENCY_KEYWORDS if kw.lower() in doc_lower
                ]
                assert hits, (
                    f"non-idempotent endpoint `{func_name}` docstring "
                    f"must explicitly warn (one of {_NON_IDEMPOTENCY_KEYWORDS}). "
                    f"Found none. Doc preview: {doc[:200]!r}"
                )


class TestSystemEndpointsFutureGuard:
    """新增 ``/api/system/*`` POST 路由必须归入白名单或黑名单，否则测试失败。"""

    def _enumerate_system_post_endpoints(self) -> list[str]:
        """枚举 notification 与 system 路由模块中全部 ``/api/system/*`` POST
        处理函数名。"""
        endpoints: list[str] = []
        for path in (_NOTIFICATION_PY, _SYSTEM_PY):
            text = path.read_text(encoding="utf-8")
            # @self.app.route("/api/system/...", methods=["POST"])
            # 或 methods=["POST", ...]
            route_pattern = re.compile(
                r"@self\.app\.route\(\s*[\"']/api/system/[^\"']*[\"']\s*,"
                r"[^)]*methods=\[[^\]]*[\"']POST[\"'][^\]]*\]"
                r"[^)]*\)\s*\n"
                r"(?:\s*@[^\n]+\n)*"  # 任意装饰器（limiter 等）
                r"\s*def\s+(\w+)\s*\(",
                re.MULTILINE,
            )
            endpoints.extend(route_pattern.findall(text))
        return endpoints

    def test_at_least_4_system_post_endpoints_found(self):
        endpoints = self._enumerate_system_post_endpoints()
        assert len(endpoints) >= 4, (
            f"expected at least 4 /api/system/* POST endpoints "
            f"(matches white+black list), but only found {len(endpoints)}: "
            f"{endpoints}. If you removed an endpoint, update "
            f"_IDEMPOTENT_SYSTEM_ENDPOINTS_WHITELIST / "
            f"_NON_IDEMPOTENT_SYSTEM_ENDPOINTS_BLACKLIST to match."
        )

    def test_every_system_post_endpoint_classified(self, subtests):
        endpoints = self._enumerate_system_post_endpoints()
        classified = set(
            _IDEMPOTENT_SYSTEM_ENDPOINTS_WHITELIST
            + _NON_IDEMPOTENT_SYSTEM_ENDPOINTS_BLACKLIST
        )
        for ep in endpoints:
            with subtests.test(endpoint=ep):
                assert ep in classified, (
                    f"future-guard: new /api/system/* POST endpoint "
                    f"`{ep}` is not in the idempotent or non-idempotent list. "
                    f"You must:\n"
                    f"  1. Decide whether `{ep}` is idempotent (same call "
                    f"N times → state converges) or non-idempotent (side "
                    f"effects on every call)\n"
                    f"  2. Add to _IDEMPOTENT_SYSTEM_ENDPOINTS_WHITELIST or "
                    f"_NON_IDEMPOTENT_SYSTEM_ENDPOINTS_BLACKLIST in "
                    f"test_feat_system_endpoint_idempotency_r318.py\n"
                    f"  3. Document the choice in `{ep}` docstring with "
                    f"an idempotency keyword (whitelist) or a non-idempotency "
                    f"warning (blacklist)"
                )
