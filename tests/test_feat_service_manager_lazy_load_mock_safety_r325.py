"""``_ensure_notification_system_loaded`` 的 lazy load 须 per-attribute null check。

与 ``web_ui_routes.notification._ensure_notification_loaded`` 同模式：short-circuit 与赋值
均检查 flag 与各 attribute，避免测试只 mock 单字段时被 import 覆盖。

三层：源码结构；mock 调用后值不变；与 notification 路由侧一致；``_ensure_*_loaded`` 白名单。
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

_SERVICE_MANAGER_PY = SRC / "ai_intervention_agent" / "service_manager.py"
_NOTIFICATION_ROUTE_PY = (
    SRC / "ai_intervention_agent" / "web_ui_routes" / "notification.py"
)


class TestLayer1SourceStructure:
    """Layer 1: ``_ensure_notification_system_loaded`` 必须有 per-attribute
    null check 同时配合 flag，不能退化回 'only check flag'。"""

    def test_source_file_exists(self):
        assert _SERVICE_MANAGER_PY.is_file()

    def test_function_defined(self):
        text = _SERVICE_MANAGER_PY.read_text(encoding="utf-8")
        assert "def _ensure_notification_system_loaded()" in text, (
            "anchor: `_ensure_notification_system_loaded` function must exist"
        )

    def test_short_circuit_checks_both_flag_and_attributes(self):
        """short-circuit 须同时检查 flag 与两个 attribute 非 None。"""
        text = _SERVICE_MANAGER_PY.read_text(encoding="utf-8")
        m = re.search(
            r"def\s+_ensure_notification_system_loaded\s*\(\s*\)[^:]*:\s*\n"
            r"(?P<body>.*?)(?=\n(?:def\s+|class\s+|@|\Z))",
            text,
            re.DOTALL,
        )
        assert m, "cannot locate _ensure_notification_system_loaded body"
        body = m.group("body")

        required_checks = (
            "_notification_initialized",
            "_notification_manager_singleton is not None",
            "_initialize_notification_system_fn is not None",
        )
        for chk in required_checks:
            assert chk in body, (
                f"_ensure_notification_system_loaded body must "
                f"contain `{chk}` in short-circuit condition. Without it, "
                f"mock.patch on attribute alone (without patching the "
                f"flag) can be overwritten by lazy import."
            )

    def test_per_attribute_null_check_in_assignment(self):
        """lazy import 后的赋值也须 per-attribute null check。"""
        text = _SERVICE_MANAGER_PY.read_text(encoding="utf-8")
        m = re.search(
            r"def\s+_ensure_notification_system_loaded\s*\(\s*\)[^:]*:\s*\n"
            r"(?P<body>.*?)(?=\n(?:def\s+|class\s+|@|\Z))",
            text,
            re.DOTALL,
        )
        assert m
        body = m.group("body")

        assert "if _notification_manager_singleton is None:" in body, (
            "assignment of `_notification_manager_singleton` must "
            "be guarded by `if ... is None:` to prevent overwriting mock."
        )
        assert "if _initialize_notification_system_fn is None:" in body, (
            "assignment of `_initialize_notification_system_fn` "
            "must be guarded similarly."
        )

    def test_function_docstring_mentions_mock_safety(self):
        text = _SERVICE_MANAGER_PY.read_text(encoding="utf-8")
        m = re.search(
            r"def\s+_ensure_notification_system_loaded\s*\(\s*\)[^:]*:\s*\n"
            r'\s*"""(?P<doc>.*?)"""',
            text,
            re.DOTALL,
        )
        assert m
        doc = m.group("doc")
        assert "mock" in doc.lower()
        assert "is not None" in doc or "non-None" in doc or "非 ``None``" in doc


class TestLayer2MockSafetyBehavior:
    """Layer 2: mock 任一 attribute（不 mock flag） → 调用 ``_ensure_*()`` →
    mock 不被覆盖。"""

    def test_mock_singleton_survives_ensure_call_when_flag_false(self):
        from ai_intervention_agent import service_manager as sm

        original = sm._notification_manager_singleton
        original_flag = sm._notification_initialized
        try:
            with patch.object(sm, "_notification_manager_singleton", "MOCK_NM_VALUE"):
                with patch.object(sm, "_notification_initialized", False):
                    sm._ensure_notification_system_loaded()
                    assert sm._notification_manager_singleton == "MOCK_NM_VALUE", (
                        "_notification_manager_singleton mock was "
                        "overwritten by lazy import! Per-attribute null "
                        "check missing or broken."
                    )
        finally:
            sm._notification_manager_singleton = original
            sm._notification_initialized = original_flag

    def test_mock_init_fn_survives_ensure_call_when_flag_false(self):
        from ai_intervention_agent import service_manager as sm

        original = sm._initialize_notification_system_fn
        original_flag = sm._notification_initialized
        try:
            with patch.object(
                sm, "_initialize_notification_system_fn", "MOCK_FN_VALUE"
            ):
                with patch.object(sm, "_notification_initialized", False):
                    sm._ensure_notification_system_loaded()
                    assert sm._initialize_notification_system_fn == "MOCK_FN_VALUE", (
                        "_initialize_notification_system_fn mock was overwritten."
                    )
        finally:
            sm._initialize_notification_system_fn = original
            sm._notification_initialized = original_flag


class TestLayer3CrossModuleConsistency:
    """Layer 3：多 attribute lazy-load 函数均用 per-attribute null check。"""

    def test_both_lazy_load_functions_use_the_per_attribute_pattern(self):
        """两个 lazy load 函数都包含 per-attribute null check。"""
        # web_ui_routes notification
        nr_text = _NOTIFICATION_ROUTE_PY.read_text(encoding="utf-8")
        nr_m = re.search(
            r"def\s+_ensure_notification_loaded\s*\(\s*\)[^:]*:\s*\n"
            r"(?P<body>.*?)(?=\n(?:def\s+|class\s+|@|\Z))",
            nr_text,
            re.DOTALL,
        )
        assert nr_m, "anchor: _ensure_notification_loaded missing"
        nr_body = nr_m.group("body")
        assert "is None" in nr_body
        # 至少 4 处 ``is None`` 检查
        is_none_count_nr = nr_body.count("is None")
        assert is_none_count_nr >= 4, (
            f"_ensure_notification_loaded has "
            f"{is_none_count_nr} `is None` checks, expected >=4"
        )

        # service_manager
        sm_text = _SERVICE_MANAGER_PY.read_text(encoding="utf-8")
        sm_m = re.search(
            r"def\s+_ensure_notification_system_loaded\s*\(\s*\)[^:]*:\s*\n"
            r"(?P<body>.*?)(?=\n(?:def\s+|class\s+|@|\Z))",
            sm_text,
            re.DOTALL,
        )
        assert sm_m, "anchor: _ensure_notification_system_loaded missing"
        sm_body = sm_m.group("body")
        is_none_count_sm = sm_body.count("is None")
        assert is_none_count_sm >= 4, (
            f"_ensure_notification_system_loaded has {is_none_count_sm} "
            f"`is None` checks, expected >=4 (short-circuit 2 + assignment 2)"
        )

    def test_codebase_has_no_unguarded_lazy_load(self):
        """``_ensure_*_loaded`` 须在已知安全名单内或为单 attribute lazy load。"""
        known_safe = {
            "_ensure_notification_loaded",
            "_ensure_notification_system_loaded",
            "_ensure_bark_provider_loaded",  # 单 attribute，无风险
            # network_security: single-attribute lazy load with extra guards
            "_ensure_network_security_config_loaded",
        }

        # 扫整个 src 目录
        src_dir = SRC / "ai_intervention_agent"
        all_funcs = set()
        for py in src_dir.rglob("*.py"):
            text = py.read_text(encoding="utf-8")
            for m in re.finditer(r"def\s+(_ensure_\w+_loaded)\s*\(", text):
                all_funcs.add(m.group(1))

        unknown = all_funcs - known_safe
        assert not unknown, (
            f"lazy-load function(s) not in known_safe list: {unknown}. "
            f"(1) audit for multi-attribute mock pollution; "
            f"(2) add to known_safe with rationale; "
            f"(3) if multi-attribute, use per-attribute null checks."
        )

    def test_network_security_loader_documents_known_safe_rationale(self):
        text = (SRC / "ai_intervention_agent" / "web_ui_security.py").read_text(
            encoding="utf-8"
        )
        m = re.search(
            r"def\s+_ensure_network_security_config_loaded\s*\(\s*self\s*\)[^:]*:\s*\n"
            r'\s*"""(?P<doc>.*?)"""',
            text,
            re.DOTALL,
        )
        assert m, "network security lazy loader docstring missing"
        doc = m.group("doc")
        for keyword in (
            "network_security_config",
            "TESTING",
            "instance lock",
        ):
            assert keyword in doc, (
                "_ensure_network_security_config_loaded known-safe rationale "
                f"must mention {keyword!r}"
            )
