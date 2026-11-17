"""``_ensure_notification_loaded`` 逐属性 lazy load，避免 ``@patch`` 被 import 覆盖。

旧逻辑只检查 ``notification_manager is None``，单独 mock ``NotificationEvent`` 时
仍会被 lazy import 换成真类。现要求每个 module 属性独立判空再赋值；mock 须保留；
结构与 bark 失败路径回归用例一致。
"""

from __future__ import annotations

import re
import sys
from pathlib import Path
from unittest.mock import patch

REPO_ROOT = Path(__file__).resolve().parent.parent
SRC = REPO_ROOT / "src"
if str(SRC) not in sys.path:
    sys.path.insert(0, str(SRC))

_NOTIFICATION_ROUTE_PY = (
    SRC / "ai_intervention_agent" / "web_ui_routes" / "notification.py"
)


class TestLayer1SourceStructure:
    """Layer 1: ``_ensure_notification_loaded`` 必须有 per-attribute null
    check，不能退化回 'only check notification_manager'。"""

    def test_source_file_exists(self):
        assert _NOTIFICATION_ROUTE_PY.is_file()

    def test_function_defined(self):
        text = _NOTIFICATION_ROUTE_PY.read_text(encoding="utf-8")
        assert "def _ensure_notification_loaded()" in text, (
            "anchor: `_ensure_notification_loaded` function must exist"
        )

    def test_per_attribute_null_check_present(self):
        """函数体必须含 4 个 per-attribute null check。"""
        text = _NOTIFICATION_ROUTE_PY.read_text(encoding="utf-8")
        m = re.search(
            r"def\s+_ensure_notification_loaded\s*\(\s*\)[^:]*:\s*\n"
            r"(?P<body>.*?)(?=\n(?:def\s+|class\s+|@|\Z))",
            text,
            re.DOTALL,
        )
        assert m, "cannot locate _ensure_notification_loaded body"
        body = m.group("body")

        required_attrs = (
            "notification_manager is None",
            "NotificationEvent is None",
            "NotificationTrigger is None",
            "NotificationType is None",
        )
        for attr_check in required_attrs:
            assert attr_check in body, (
                f"_ensure_notification_loaded body must contain "
                f"per-attribute null check `{attr_check}`. Without it, "
                f"mock.patch on one attribute can be overwritten by lazy "
                f"import when other attributes are still None."
            )


class TestLayer2MockSafetyBehavior:
    """Layer 2: mock 任一 attribute 后调 ``_ensure_notification_loaded()``,
    mock 不能被覆盖。"""

    def test_mock_notification_event_survives_ensure_call(self):
        from ai_intervention_agent.web_ui_routes import notification as nr

        original_ne = nr.NotificationEvent
        original_nm = nr.notification_manager
        try:
            with patch.object(nr, "NotificationEvent", "MOCK_NE_VALUE"):
                with patch.object(nr, "notification_manager", None):
                    nr._ensure_notification_loaded()
                    assert nr.NotificationEvent == "MOCK_NE_VALUE", (
                        "NotificationEvent mock was overwritten by "
                        "lazy import! Per-attribute null check missing or "
                        "broken."
                    )
        finally:
            nr.NotificationEvent = original_ne
            nr.notification_manager = original_nm

    def test_mock_notification_type_survives_ensure_call(self):
        from ai_intervention_agent.web_ui_routes import notification as nr

        original = nr.NotificationType
        original_nm = nr.notification_manager
        try:
            with patch.object(nr, "NotificationType", "MOCK_NTY_VALUE"):
                with patch.object(nr, "notification_manager", None):
                    nr._ensure_notification_loaded()
                    assert nr.NotificationType == "MOCK_NTY_VALUE", (
                        "NotificationType mock overwritten by lazy import."
                    )
        finally:
            nr.NotificationType = original
            nr.notification_manager = original_nm

    def test_mock_notification_trigger_survives_ensure_call(self):
        from ai_intervention_agent.web_ui_routes import notification as nr

        original = nr.NotificationTrigger
        original_nm = nr.notification_manager
        try:
            with patch.object(nr, "NotificationTrigger", "MOCK_NT_VALUE"):
                with patch.object(nr, "notification_manager", None):
                    nr._ensure_notification_loaded()
                    assert nr.NotificationTrigger == "MOCK_NT_VALUE", (
                        "NotificationTrigger mock overwritten by lazy import."
                    )
        finally:
            nr.NotificationTrigger = original
            nr.notification_manager = original_nm

    def test_all_already_loaded_short_circuits_to_early_return(self):
        """如果全部 4 个 attribute 已 non-None，函数应直接 return，不进入
        import 分支（全部已加载时须零成本 early return）。"""
        from ai_intervention_agent.web_ui_routes import notification as nr

        with patch.object(nr, "NotificationEvent", "SENTINEL_NE"):
            with patch.object(nr, "NotificationTrigger", "SENTINEL_NT"):
                with patch.object(nr, "NotificationType", "SENTINEL_NTY"):
                    with patch.object(nr, "notification_manager", "SENTINEL_NM"):
                        nr._ensure_notification_loaded()
                        assert nr.NotificationEvent == "SENTINEL_NE"
                        assert nr.NotificationTrigger == "SENTINEL_NT"
                        assert nr.NotificationType == "SENTINEL_NTY"
                        assert nr.notification_manager == "SENTINEL_NM"


class TestLayer3BugRegressionGuard:
    """Layer 3: 模拟 bark 测试的 mock 模式，防止 lazy load 再次覆盖 patch。"""

    def test_partial_mock_with_none_notification_manager_works(self):
        """模拟 ``test_bark_send_fail_with_detail_no_status_code`` 的
        mock 模式：只 patch NotificationEvent, notification_manager 保持
        实际状态（可能 None 可能非 None）。无论 notification_manager 是什
        么，mock 必须存活到 lazy load 之后。"""
        from ai_intervention_agent.web_ui_routes import notification as nr

        original = nr.NotificationEvent
        try:
            # 强制 NotificationEvent = mock，但不动 notification_manager
            with patch.object(nr, "NotificationEvent", "BUG_REGRESSION_SENTINEL"):
                # 第一次调用（无论 notification_manager 状态如何）
                nr._ensure_notification_loaded()
                assert nr.NotificationEvent == "BUG_REGRESSION_SENTINEL", (
                    "BUG REGRESSION: NotificationEvent mock was "
                    "overwritten! The Mar-27-2026 bark test pollution "
                    "bug is back. Re-apply per-attribute null check."
                )
        finally:
            nr.NotificationEvent = original
