"""UI 下线后仍保留的后端路由，必须在注释里写明保留的理由；排障文档 §13 只讲后端。

五个路由的装饰器正上方有一段注释，说明它为什么还在；
中英文排障文档 §13 说明应用内面板已移除，也不再把 UI 当作复现路径。
"""

from __future__ import annotations

import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
ROUTES_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui_routes"
TASK_PY = ROUTES_DIR / "task.py"
NOTIFICATION_PY = ROUTES_DIR / "notification.py"
SYSTEM_PY = ROUTES_DIR / "system.py"
TROUBLE_EN = REPO_ROOT / "docs" / "troubleshooting.md"
TROUBLE_ZH = REPO_ROOT / "docs" / "troubleshooting.zh-CN.md"


def _read(p: Path) -> str:
    return p.read_text(encoding="utf-8")


def _comment_block_above(src: str, route: str) -> str | None:
    """路由装饰器正上方连续的 ``#`` 注释行；找不到装饰器时返回 None。"""
    lines = src.splitlines()
    decorator = f'@self.app.route("{route}"'
    for index, line in enumerate(lines):
        if line.strip().startswith(decorator):
            block: list[str] = []
            cursor = index - 1
            while cursor >= 0 and lines[cursor].strip().startswith("#"):
                block.append(lines[cursor].strip())
                cursor -= 1
            return "\n".join(reversed(block))
    return None


class TestBackendRouteNotesPresent(unittest.TestCase):
    """每个"UI 已下线、后端保留"的路由，上方都有解释保留理由的注释。"""

    def _assert_kept_with_reason(self, src: str, route: str, file_label: str) -> None:
        block = _comment_block_above(src, route)
        self.assertIsNotNone(
            block,
            f"{file_label} 未找到路由注册：{route}（不应被 prune）",
        )
        assert block is not None
        self.assertIn(
            "保留",
            block,
            f"{file_label} 的路由 {route} 上方必须有注释，说明 UI 移除后为何仍保留（防止后续误 prune）",
        )

    def test_export_route_has_note(self) -> None:
        self._assert_kept_with_reason(_read(TASK_PY), "/api/tasks/export", "task.py")

    def test_notifications_test_route_has_note(self) -> None:
        self._assert_kept_with_reason(
            _read(NOTIFICATION_PY), "/api/system/notifications/test", "notification.py"
        )

    def test_sse_stats_route_has_note(self) -> None:
        self._assert_kept_with_reason(
            _read(SYSTEM_PY), "/api/system/sse-stats", "system.py"
        )

    def test_health_route_has_note(self) -> None:
        self._assert_kept_with_reason(
            _read(SYSTEM_PY), "/api/system/health", "system.py"
        )

    def test_recent_logs_route_has_note(self) -> None:
        self._assert_kept_with_reason(
            _read(SYSTEM_PY), "/api/system/recent-logs", "system.py"
        )


class TestTroubleshootingDocsMigrated(unittest.TestCase):
    """``docs/troubleshooting.*`` § 13 只讲后端接口。"""

    def test_en_doc_has_status_note(self) -> None:
        content = _read(TROUBLE_EN)
        self.assertIn(
            "in-app dashboards that consumed these endpoints were removed",
            content,
            "docs/troubleshooting.md § 13 必须说明应用内面板已移除",
        )
        # 不应再引用已删除的系统端点载荷契约测试路径
        self.assertNotIn(
            "tests/test_system_endpoint_payload_contract_r154.py",
            content,
            "§ 13 不应再引导读者跑已删除的测试文件",
        )

    def test_zh_doc_has_status_note(self) -> None:
        content = _read(TROUBLE_ZH)
        self.assertIn(
            "消费这些端点的应用内面板已移除",
            content,
            "docs/troubleshooting.zh-CN.md § 13 必须说明应用内面板已移除",
        )
        self.assertNotIn(
            "tests/test_system_endpoint_payload_contract_r154.py",
            content,
            "§ 13 不应再引导读者跑已删除的测试文件",
        )

    def test_en_doc_no_longer_promises_ui_repro(self) -> None:
        """§ 13 不应再用"Activity Dashboard's Recent logs row stays '—'"
        这种 UI 复现路径作为主症状（UI 已不存在）。"""
        content = _read(TROUBLE_EN)
        # 整段连续 UI 文案不应再作为"症状"列表项出现
        self.assertNotRegex(
            content,
            r"-\s+The\s+Activity\s+Dashboard's\s+`Recent\s+logs`\s+row\s+stays",
            "§ 13 不应再以 Activity Dashboard UI 行作为复现症状",
        )

    def test_zh_doc_no_longer_promises_ui_repro(self) -> None:
        content = _read(TROUBLE_ZH)
        self.assertNotRegex(
            content,
            r"-\s+Activity\s+Dashboard\s+的「近期日志」行一直显示",
            "§ 13 不应再以 Activity Dashboard UI 行作为复现症状",
        )


if __name__ == "__main__":
    unittest.main()
