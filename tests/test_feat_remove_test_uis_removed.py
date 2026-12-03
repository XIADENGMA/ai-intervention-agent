"""设置页自检与活动面板 UI 已移除，对应系统 API 仍保留。

前端 HTML/CSS/locale/JS 与模板版本号不得再出现这两块 UI。

后端须保留：``POST /api/system/notifications/test``、``GET /api/system/health``、
``GET /api/system/sse-stats``、``GET /api/system/recent-logs``。

切换到 Rust 之后：四个路由读 ``contract/routes.json``（原来读 Flask 路由文件）。读 Python 模板
上下文（``web_ui.py``）的类和读 Flask 响应字段的类随 Python 服务移除。
"""

from __future__ import annotations

import json
import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
WEB_UI_HTML = REPO_ROOT / "src" / "ai_intervention_agent" / "templates" / "web_ui.html"
MAIN_CSS = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "css" / "main.css"
ROUTES_JSON = REPO_ROOT / "contract" / "routes.json"
EN_LOCALE = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales" / "en.json"
)
ZH_LOCALE = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales" / "zh-CN.json"
)
PSEUDO_LOCALE = (
    REPO_ROOT
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "locales"
    / "_pseudo"
    / "pseudo.json"
)
STATIC_JS_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js"


def _read(p: Path) -> str:
    return p.read_text(encoding="utf-8")


def _strip_html_comments(src: str) -> str:
    """剥离 ``<!-- ... -->`` 注释（含跨行），便于检查"活代码"中是否引用某 ID/资源。

    我们在移除按钮时会留下解释性注释（提及历史 ID / JS 文件名），但这些
    并不会被浏览器渲染或加载，不应被回归契约误判为"未移除"。
    """
    return re.sub(r"<!--.*?-->", "", src, flags=re.DOTALL)


class TestFrontendDomRemoved(unittest.TestCase):
    """两个 setting-item 必须从模板中物理消失。"""

    def setUp(self) -> None:
        # 用"剥离注释后的活代码"做检查；移除处常留解释性注释，
        # 注释里会提到历史 ID / 文件名，但浏览器不会渲染或加载它们。
        self.html = _strip_html_comments(_read(WEB_UI_HTML))

    def test_system_notification_test_button_id_absent(self) -> None:
        self.assertNotIn(
            'id="system-notification-test-btn"',
            self.html,
            "system self-test button 已移除，不应再出现在模板中",
        )

    def test_system_notification_test_status_id_absent(self) -> None:
        self.assertNotIn('id="system-notification-test-status"', self.html)
        self.assertNotIn('id="system-notification-test-probe"', self.html)
        self.assertNotIn('id="system-notification-test-history-toggle"', self.html)
        self.assertNotIn('id="system-notification-test-history-list"', self.html)

    def test_activity_dashboard_ids_absent(self) -> None:
        self.assertNotIn('id="activity-dashboard"', self.html)
        self.assertNotIn('id="activity-dashboard-toggle"', self.html)
        self.assertNotIn('id="activity-dashboard-body"', self.html)

    def test_no_script_tag_for_removed_modules(self) -> None:
        self.assertNotIn("notification_test_button.js", self.html)
        self.assertNotIn("activity_dashboard.js", self.html)


class TestJsModulesDeleted(unittest.TestCase):
    """两个 JS 物理文件（与所有 .min / .br / .gz 派生件）必须缺席。"""

    def test_source_modules_deleted(self) -> None:
        self.assertFalse(
            (STATIC_JS_DIR / "notification_test_button.js").exists(),
            "notification_test_button.js 应已删除",
        )
        self.assertFalse(
            (STATIC_JS_DIR / "activity_dashboard.js").exists(),
            "activity_dashboard.js 应已删除",
        )

    def test_no_build_artifacts_remain(self) -> None:
        """``.min.js`` / ``.br`` / ``.gz`` 派生件不应残留。"""
        stragglers = sorted(STATIC_JS_DIR.glob("notification_test_button*")) + sorted(
            STATIC_JS_DIR.glob("activity_dashboard*")
        )
        self.assertEqual(
            stragglers,
            [],
            f"以下构建产物应被清理：{[p.name for p in stragglers]}",
        )


class TestLocalesCleanedUp(unittest.TestCase):
    """系列 ``systemTest*`` / ``activityDashboard*`` keys 必须从所有 locale 删干净。"""

    PATTERNS = (
        '"testSystemBtn"',
        '"testSystemHint"',
        '"systemTestSending"',
        '"systemTestSuccess"',
        '"systemTestNoProviders"',
        '"systemTestDisabled"',
        '"systemTestRateLimited"',
        '"systemTestUnavailable"',
        '"systemTestNetworkError"',
        '"systemTestFailed"',
        '"systemTestProbing"',
        '"systemTestProbeProviderSuccess"',
        '"systemTestProbeProviderSuccessNoAge"',
        '"systemTestProbeProviderFailure"',
        '"systemTestProbeProviderStale"',
        '"systemTestProbeProviderSkipped"',
        '"systemTestProbeProviderUnknown"',
        '"systemTestHistoryToggle"',
        '"systemTestHistoryEmpty"',
        '"systemTestHistoryAgeJustNow"',
        '"systemTestHistoryAgeSeconds"',
        '"systemTestHistoryAgeMinutes"',
        '"systemTestHistoryAgeHours"',
        '"systemTestHistoryAgeDays"',
        '"systemTestHistoryVerdictSuccess"',
        '"systemTestHistoryVerdictWarning"',
        '"systemTestHistoryVerdictError"',
        '"systemTestHistoryVerdictUnknown"',
        '"activityDashboardToggle"',
        '"activityDashboardHint"',
        '"activityDashboardRowTasks"',
        '"activityDashboardRowSse"',
        '"activityDashboardRowLatency"',
        '"activityDashboardRowNotif"',
        '"activityDashboardRowHealth"',
        '"activityDashboardRowLogs"',
        '"activityDashboardTasksValue"',
        '"activityDashboardSseValue"',
        '"activityDashboardLatencyEmpty"',
        '"activityDashboardLatencyValue"',
        '"activityDashboardNotifEmpty"',
        '"activityDashboardNotifLine"',
        '"activityDashboardHealthValue"',
        '"activityDashboardLogsValue"',
        '"activityDashboardLogsExpand"',
        '"activityDashboardLogsCollapse"',
        '"activityDashboardLogsEmpty"',
        '"activityDashboardLogsShowMore"',
        '"activityDashboardLogsShowDefault"',
    )

    def _assert_clean(self, path: Path) -> None:
        content = _read(path)
        leftovers = [pat for pat in self.PATTERNS if pat in content]
        self.assertEqual(
            leftovers,
            [],
            f"{path.name} 中残留以下已下线 key：{leftovers}",
        )

    def test_en_locale_clean(self) -> None:
        self._assert_clean(EN_LOCALE)

    def test_zh_locale_clean(self) -> None:
        self._assert_clean(ZH_LOCALE)

    def test_pseudo_locale_clean(self) -> None:
        self._assert_clean(PSEUDO_LOCALE)


class TestCssAuxClassesRemoved(unittest.TestCase):
    """``.self-test-history*`` 与 ``.activity-dashboard-*`` 选择器应已清理。"""

    def setUp(self) -> None:
        self.css = _read(MAIN_CSS)

    def test_no_self_test_history_selectors(self) -> None:
        self.assertNotRegex(
            self.css,
            r"\.self-test-history(?:[\s,{:.]|-\w)",
            "main.css 不应再有 .self-test-history* 选择器",
        )

    def test_no_activity_dashboard_selectors(self) -> None:
        self.assertNotRegex(
            self.css,
            r"\.activity-dashboard(?:[\s,{:]|-\w)",
            "main.css 不应再有 .activity-dashboard-* 选择器",
        )


class TestBackendApisPreserved(unittest.TestCase):
    """后端 4 个 API endpoint 必须仍在录下的路由表里。"""

    def setUp(self) -> None:
        routes = json.loads(_read(ROUTES_JSON))["routes"]
        self.registered = {(r["path"], m) for r in routes for m in r["methods"]}

    def test_notifications_test_route_registered(self) -> None:
        self.assertIn(
            ("/api/system/notifications/test", "POST"),
            self.registered,
            "/api/system/notifications/test 必须保留 —— CI / 烟测脚本仍依赖",
        )

    def test_health_route_registered(self) -> None:
        self.assertIn(
            ("/api/system/health", "GET"),
            self.registered,
            "/api/system/health 必须保留 —— Prometheus / k8s probe 仍依赖",
        )

    def test_sse_stats_route_registered(self) -> None:
        self.assertIn(
            ("/api/system/sse-stats", "GET"),
            self.registered,
            "/api/system/sse-stats 必须保留",
        )

    def test_recent_logs_route_registered(self) -> None:
        self.assertIn(
            ("/api/system/recent-logs", "GET"),
            self.registered,
            "/api/system/recent-logs 必须保留",
        )


class TestStaleHookFilesPruned(unittest.TestCase):
    """老 invariant 测试文件已 prune（保护 housekeeping 不被反向恢复）。"""

    STALE_FILES = (
        "tests/test_notification_test_button_r146.py",
        "tests/test_notification_test_button_health_followup_r147.py",
        "tests/test_notification_test_button_baseline_delta_r148.py",
        "tests/test_notification_test_button_history_r150.py",
        "tests/test_activity_dashboard_r152.py",
        "tests/test_activity_dashboard_logs_expand_r153.py",
        "tests/test_activity_dashboard_expanded_state_r155.py",
        "tests/test_activity_dashboard_logs_show_more_r156.py",
        "tests/test_housekeeping_r151.py",
        "tests/test_system_endpoint_payload_contract_r154.py",
    )

    def test_all_stale_tests_removed(self) -> None:
        present = [f for f in self.STALE_FILES if (REPO_ROOT / f).exists()]
        self.assertEqual(
            present,
            [],
            f"以下过时测试文件应已删除，仍残留：{present}",
        )


if __name__ == "__main__":
    unittest.main()
