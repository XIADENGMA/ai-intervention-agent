"""Settings 页的 Export task history UI 已移除；后端导出 API 保留。

删除 ``web_ui.html``、``settings-manager.js``、``main.css`` 与各 locale 中
与 export tasks 相关的 DOM、脚本、样式和 ``settings.exportTasks`` 键。

``POST /api/tasks/export`` 仍在 ``web_ui_routes/tasks.py``。若重新加入 UI，
须改本测试并在 CHANGELOG 写明。
"""

from __future__ import annotations

import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
HTML = REPO_ROOT / "src" / "ai_intervention_agent" / "templates" / "web_ui.html"
SETTINGS_JS = (
    REPO_ROOT
    / "src"
    / "ai_intervention_agent"
    / "static"
    / "js"
    / "settings-manager.js"
)
MAIN_CSS = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "css" / "main.css"
LOCALES_DIR = REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "locales"
TASKS_ROUTE = REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui_routes" / "task.py"


class TestHtmlExportTasksUiRemoved(unittest.TestCase):
    src = HTML.read_text(encoding="utf-8")

    def test_no_export_tasks_row_class(self) -> None:
        self.assertNotIn(
            'class="setting-item export-tasks-row"',
            self.src,
            "``.export-tasks-row`` div 必须从 web_ui.html 移除",
        )

    def test_no_export_tasks_format_id(self) -> None:
        self.assertNotIn(
            'id="export-tasks-format"',
            self.src,
            "``#export-tasks-format`` select 必须从 web_ui.html 移除",
        )

    def test_no_export_tasks_link_id(self) -> None:
        self.assertNotIn(
            'id="export-tasks-link"',
            self.src,
            "``#export-tasks-link`` anchor 必须从 web_ui.html 移除",
        )

    def test_no_export_tasks_btn_class_usage(self) -> None:
        """匹配实际 HTML attribute 写法，不扫注释里的旧 ID 文本。"""
        self.assertNotIn(
            'class="btn btn-secondary export-tasks-btn"',
            self.src,
            "``.export-tasks-btn`` class 用法必须从 web_ui.html 移除",
        )

    def test_no_export_tasks_i18n_keys_referenced(self) -> None:
        for sub in ("label", "formatLabel", "json", "markdown", "download"):
            key = f"settings.exportTasks.{sub}"
            self.assertNotIn(
                key,
                self.src,
                f'``data-i18n="{key}"`` 必须从 web_ui.html 移除',
            )


class TestSettingsManagerJsWireFunctionRemoved(unittest.TestCase):
    src = SETTINGS_JS.read_text(encoding="utf-8")

    def test_no_wire_function_definition(self) -> None:
        self.assertNotRegex(
            self.src,
            r"_wireExportTasksControls\s*\(\s*\)\s*\{",
            "``_wireExportTasksControls()`` 函数定义必须从 settings-manager.js 移除",
        )

    def test_no_wire_function_invocation(self) -> None:
        self.assertNotIn(
            "this._wireExportTasksControls()",
            self.src,
            "``this._wireExportTasksControls()`` 调用必须从 settings-manager.js 移除",
        )

    def test_no_export_tasks_dom_query(self) -> None:
        for dom_id in ("export-tasks-format", "export-tasks-link"):
            self.assertNotIn(
                dom_id,
                self.src,
                f"``{dom_id}`` DOM 查询必须从 settings-manager.js 移除",
            )


class TestMainCssExportTasksRulesRemoved(unittest.TestCase):
    src = MAIN_CSS.read_text(encoding="utf-8")

    def test_no_export_tasks_row_selector(self) -> None:
        self.assertNotRegex(
            self.src,
            r"^\.export-tasks-row\s*\{",
            "``.export-tasks-row { ... }`` CSS 规则必须从 main.css 移除",
        )

    def test_no_export_tasks_label_selector(self) -> None:
        self.assertNotRegex(
            self.src,
            r"^\.export-tasks-label\s*\{",
            "``.export-tasks-label { ... }`` CSS 规则必须从 main.css 移除",
        )

    def test_no_export_tasks_format_selector(self) -> None:
        self.assertNotRegex(
            self.src,
            r"^\.export-tasks-format\s*\{",
            "``.export-tasks-format { ... }`` CSS 规则必须从 main.css 移除",
        )

    def test_no_export_tasks_btn_selector(self) -> None:
        self.assertNotRegex(
            self.src,
            r"^\.export-tasks-btn\s*\{",
            "``.export-tasks-btn { ... }`` CSS 规则必须从 main.css 移除",
        )


class TestLocalesExportTasksKeysRemoved(unittest.TestCase):
    def test_en_locale_no_export_tasks_key(self) -> None:
        text = (LOCALES_DIR / "en.json").read_text(encoding="utf-8")
        self.assertNotIn(
            '"exportTasks"',
            text,
            "en.json settings.exportTasks 顶级 object 必须移除",
        )

    def test_zh_cn_locale_no_export_tasks_key(self) -> None:
        text = (LOCALES_DIR / "zh-CN.json").read_text(encoding="utf-8")
        self.assertNotIn(
            '"exportTasks"',
            text,
            "zh-CN.json settings.exportTasks 顶级 object 必须移除",
        )

    def test_zh_tw_locale_no_export_tasks_key(self) -> None:
        text = (LOCALES_DIR / "zh-TW.json").read_text(encoding="utf-8")
        self.assertNotIn(
            '"exportTasks"',
            text,
            "zh-TW.json settings.exportTasks 顶级 object 必须移除",
        )

    def test_pseudo_locale_no_export_tasks_key(self) -> None:
        text = (LOCALES_DIR / "_pseudo" / "pseudo.json").read_text(encoding="utf-8")
        self.assertNotIn(
            '"exportTasks"',
            text,
            "pseudo.json settings.exportTasks 顶级 object 必须移除",
        )


class TestBackendApiRoutePreserved(unittest.TestCase):
    """后端 ``/api/tasks/export`` 路由必须仍在。"""

    def test_tasks_route_module_exists(self) -> None:
        self.assertTrue(
            TASKS_ROUTE.exists(),
            "web_ui_routes/task.py 必须存在 (后端 API 保留)",
        )

    def test_export_endpoint_still_registered(self) -> None:
        text = TASKS_ROUTE.read_text(encoding="utf-8")
        self.assertRegex(
            text,
            r"/api/tasks/export|export_tasks",
            "``/api/tasks/export`` 后端路由必须保留（其他用例依赖；"
            "用户偏好只移除前端入口）",
        )


if __name__ == "__main__":
    unittest.main()
