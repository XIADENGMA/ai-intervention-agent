"""``web_timeout``（5000 ms）在五处 Python 定义须一致。

权威值在 ``shared_types.NotificationSectionConfig``；还须与
``notification_manager`` 类默认、``cfg.get`` fallback、
``config.toml.default`` 及 ``web_ui_routes/notification.py`` 对齐。
改一处必须同步其余，避免缺 key 时 fallback 与 Pydantic 默认分叉。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SHARED_TYPES_PY = REPO_ROOT / "src" / "ai_intervention_agent" / "shared_types.py"
NOTIFICATION_MANAGER_PY = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "notification_manager.py"
)
NOTIFICATION_ROUTE_PY = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui_routes" / "notification.py"
)
CONFIG_TOML_DEFAULT = REPO_ROOT / "config.toml.default"


class TestWebTimeoutCrossSourceR284(unittest.TestCase):
    """五处 ``web_timeout`` 定义均须为 5000 ms。"""

    AUTHORITATIVE_VALUE = 5000

    def test_shared_types_pydantic_default(self) -> None:
        """``NotificationSectionConfig.web_timeout`` Pydantic 默认 = 5000。"""
        src = SHARED_TYPES_PY.read_text(encoding="utf-8")
        # 解析 ``web_timeout: Annotated[...5000...] = 5000``
        pattern = re.compile(
            r"web_timeout\s*:\s*Annotated\[.*?5000.*?\]\s*=\s*5000",
            re.DOTALL,
        )
        self.assertRegex(
            src,
            pattern,
            "shared_types.NotificationSectionConfig.web_timeout 必须 "
            "保持 ``Annotated[...5000...] = 5000`` (clamp default + field "
            "default 都是 5000，作为跨源 web_timeout 契约的 authoritative "
            "source)",
        )

    def test_config_toml_default(self) -> None:
        """``config.toml.default`` 里 ``web_timeout = 5000``。"""
        src = CONFIG_TOML_DEFAULT.read_text(encoding="utf-8")
        self.assertRegex(
            src,
            re.compile(r"^web_timeout\s*=\s*5000\b", re.MULTILINE),
            "config.toml.default 里 ``web_timeout = 5000`` 必须保留。"
            "如果改 Pydantic default，必须同步改这里，否则新用户拿 Pydantic "
            "值，但用户 init 后 disk 拷贝的 config 还是旧值。",
        )

    def test_notification_manager_cls_default(self) -> None:
        """``NotificationConfig.web_timeout`` 类默认 = 5000。"""
        src = NOTIFICATION_MANAGER_PY.read_text(encoding="utf-8")
        self.assertRegex(
            src,
            r"web_timeout\s*:\s*int\s*=\s*5000\b",
            "notification_manager.NotificationConfig.web_timeout 类 "
            "默认必须 = 5000 (mirror Pydantic authoritative)",
        )

    def test_notification_manager_init_fallback(self) -> None:
        """``__init__`` 里 ``cfg.get(\"web_timeout\", 5000)`` fallback。"""
        src = NOTIFICATION_MANAGER_PY.read_text(encoding="utf-8")
        matches = re.findall(
            r'cfg\.get\(\s*[\'"]web_timeout[\'"]\s*,\s*(\d+)\s*\)',
            src,
        )
        self.assertGreaterEqual(
            len(matches),
            2,
            "notification_manager.py 必须至少 2 处 "
            '``cfg.get("web_timeout", 5000)`` fallback '
            "(__init__ + runtime reload)",
        )
        for val in matches:
            self.assertEqual(
                int(val),
                self.AUTHORITATIVE_VALUE,
                f'notification_manager.py ``cfg.get("web_timeout", '
                f"{val})`` fallback 值 ({val}) 必须 = "
                f"{self.AUTHORITATIVE_VALUE} (Pydantic authoritative)",
            )

    def test_notification_route_normalize_default(self) -> None:
        """``web_ui_routes/notification.py::normalize_web_timeout`` 内
        ``notification_config.get("web_timeout", 5000)``。"""
        src = NOTIFICATION_ROUTE_PY.read_text(encoding="utf-8")
        match = re.search(
            r'notification_config\.get\(\s*[\'"]web_timeout[\'"]\s*,\s*(\d+)\s*\)',
            src,
        )
        self.assertIsNotNone(
            match,
            "web_ui_routes/notification.py 必须有 "
            '``notification_config.get("web_timeout", 5000)`` fallback '
            "(normalize_web_timeout closure 内)",
        )
        assert match is not None
        self.assertEqual(
            int(match.group(1)),
            self.AUTHORITATIVE_VALUE,
            f"normalize_web_timeout 的 fallback 值 ({match.group(1)}) "
            f"必须 = {self.AUTHORITATIVE_VALUE}",
        )

    def test_r284_anchor_in_docstring(self) -> None:
        """本文件 docstring 须列出五处权威来源路径/模块名。"""
        self_src = Path(__file__).read_text(encoding="utf-8")
        for marker in (
            "shared_types",
            "NotificationSectionConfig",
            "notification_manager.py",
            "config.toml.default",
            "web_ui_routes/notification.py",
        ):
            self.assertIn(
                marker,
                self_src,
                f"测试文件 docstring 必须提到 ``{marker}``",
            )


if __name__ == "__main__":
    unittest.main()
