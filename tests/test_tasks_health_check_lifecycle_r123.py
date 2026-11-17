"""``multi_task.js`` 30s 健康检查 ``setInterval`` 须可清理。

``startTasksHealthCheck`` / ``stopTasksHealthCheck`` 幂等；id 存
``window.tasksHealthCheckTimer``；``visibilitychange``（hidden）与
``beforeunload`` 须调用 stop；``multiTaskModule`` 导出两函数。
``initMultiTaskSupport`` 内不得再有裸 ``setInterval``。静态扫描锁契约。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
MULTI_TASK_JS = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "static" / "js" / "multi_task.js"
)


class TestHealthCheckTimerHasHandle(unittest.TestCase):
    """``setInterval(...)`` 必须把返回值赋给 ``window.tasksHealthCheckTimer``。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.src = MULTI_TASK_JS.read_text(encoding="utf-8")

    def test_health_check_setinterval_assigns_to_window_handle(self) -> None:
        """``startTasksHealthCheck`` 内 ``setInterval`` 的返回值必须保存。"""
        # 锚点：``function startTasksHealthCheck() {``
        start = self.src.find("function startTasksHealthCheck()")
        self.assertGreater(
            start,
            0,
            "找不到 startTasksHealthCheck 函数定义",
        )
        # 函数体大致到 next ``\nfunction `` 或 ``\n}`` 结束
        end = self.src.find("\nfunction ", start + 1)
        self.assertGreater(end, start, "找不到 startTasksHealthCheck 函数体结束")
        body = self.src[start:end]

        # 必须有形如 ``window.tasksHealthCheckTimer = setInterval(`` 的赋值
        self.assertRegex(
            body,
            r"window\.tasksHealthCheckTimer\s*=\s*setInterval\s*\(",
            "startTasksHealthCheck 必须把 setInterval 返回值赋给 "
            "window.tasksHealthCheckTimer；裸 setInterval 不保存 id "
            "则无法 clearInterval。",
        )

        # 必须有幂等检查：已有 timer 时 return / no-op
        self.assertRegex(
            body,
            r"if\s*\(\s*window\.tasksHealthCheckTimer\s*\)\s*\{",
            "startTasksHealthCheck 必须在已有 timer 时 early-return"
            "（幂等性），避免 init 被重复调用时累积多个并行 interval",
        )

    def test_stop_health_check_clears_timer_handle(self) -> None:
        """``stopTasksHealthCheck`` 必须 ``clearInterval`` 并置 null。"""
        start = self.src.find("function stopTasksHealthCheck()")
        self.assertGreater(
            start,
            0,
            "找不到 stopTasksHealthCheck 函数定义",
        )
        end = self.src.find("\nfunction ", start + 1)
        # stopTasksHealthCheck 可能是文件最后一个函数，没有下一个 ``\nfunction ``
        if end < 0:
            end = len(self.src)
        body = self.src[start:end]

        self.assertIn(
            "clearInterval(window.tasksHealthCheckTimer)",
            body,
            "stopTasksHealthCheck 必须 clearInterval(window.tasksHealthCheckTimer)",
        )
        self.assertRegex(
            body,
            r"window\.tasksHealthCheckTimer\s*=\s*null",
            "stopTasksHealthCheck 必须把 window.tasksHealthCheckTimer 置 null"
            "（让下次 startTasksHealthCheck 能再次启动，幂等保证）",
        )

    def test_health_check_timer_global_default_null(self) -> None:
        """``window.tasksHealthCheckTimer`` 必须有 ``= null`` 的默认初始化。"""
        # 用宽松正则避免被 if-block 内部缩进格式干扰
        self.assertRegex(
            self.src,
            r"window\.tasksHealthCheckTimer\s*=\s*null",
            "必须给 window.tasksHealthCheckTimer 提供默认 null 初始化"
            "（与文件顶部 tasksPollingTimer / newTaskHintTimer 等保持"
            "对称）",
        )


class TestVisibilityChangeStopsHealthCheck(unittest.TestCase):
    """``visibilitychange`` 事件 handler hidden 分支必须 stopTasksHealthCheck。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.src = MULTI_TASK_JS.read_text(encoding="utf-8")

    def test_visibility_handler_calls_stop_health_check_on_hidden(self) -> None:
        """visibilitychange handler 的 ``document.hidden`` 分支应同步停健康检查。"""
        # 锚点：``visibilitychange``
        start = self.src.find('"visibilitychange"')
        self.assertGreater(start, 0, "找不到 visibilitychange 事件注册")
        # handler body：括号平衡截取（避免 ``});`` 启发式提前截断）
        func_kw = self.src.find("function", start)
        self.assertGreater(func_kw, start, "找不到 visibilitychange handler function")
        open_brace = self.src.find("{", func_kw)
        self.assertGreater(open_brace, func_kw, "找不到 handler 开括号")
        depth = 1
        i = open_brace + 1
        while i < len(self.src) and depth > 0:
            char = self.src[i]
            if char == "{":
                depth += 1
            elif char == "}":
                depth -= 1
            i += 1
        self.assertEqual(depth, 0, "visibilitychange handler 括号不平衡")
        body = self.src[start:i]

        # hidden 分支必须包含 stopTasksHealthCheck
        # 用 if (document.hidden) { ... stopTasksHealthCheck ... } 的宽松匹配
        hidden_branch = re.search(
            r"if\s*\(\s*document\.hidden\s*\)\s*\{(.*?)\}\s*else",
            body,
            re.DOTALL,
        )
        self.assertIsNotNone(
            hidden_branch,
            f"找不到 if (document.hidden) {{ ... }} else 分支结构；"
            f"visibilitychange handler 应同时处理 hidden / 非 hidden 两路。"
            f"实际 handler 片段: {body[:200]!r}",
        )
        # narrowing for ty
        assert hidden_branch is not None
        hidden_body = hidden_branch.group(1)
        self.assertIn(
            "stopTasksHealthCheck()",
            hidden_body,
            "visibilitychange hidden 分支必须调 stopTasksHealthCheck()；"
            "只停 polling 不停 health check 时，后台 30s tick 仍会消耗 CPU",
        )


class TestBeforeUnloadStopsHealthCheck(unittest.TestCase):
    """``beforeunload`` handler 必须 stopTasksHealthCheck（防 timer leak）。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.src = MULTI_TASK_JS.read_text(encoding="utf-8")

    def test_beforeunload_handler_calls_stop_health_check(self) -> None:
        """beforeunload handler 必须同时调 stopTasksPolling + stopTasksHealthCheck。"""
        start = self.src.find('"beforeunload"')
        self.assertGreater(start, 0, "找不到 beforeunload 事件注册")
        end = self.src.find("});", start)
        self.assertGreater(end, start, "找不到 beforeunload handler 结束")
        body = self.src[start:end]

        self.assertIn(
            "stopTasksPolling()",
            body,
            "beforeunload 必须 stopTasksPolling（已有契约，本测试顺便锁）",
        )
        self.assertIn(
            "stopTasksHealthCheck()",
            body,
            "beforeunload 必须同时 stopTasksHealthCheck()——避免 jsdom / "
            "SPA 内嵌场景跨页面 leak timer ref",
        )


class TestModuleExportSurface(unittest.TestCase):
    """``window.multiTaskModule`` 必须 export ``start/stopTasksHealthCheck``。"""

    @classmethod
    def setUpClass(cls) -> None:
        cls.src = MULTI_TASK_JS.read_text(encoding="utf-8")

    def test_module_exports_start_health_check(self) -> None:
        # 锚点：``window.multiTaskModule = {``
        start = self.src.find("window.multiTaskModule = {")
        self.assertGreater(start, 0, "找不到 window.multiTaskModule export 块")
        end = self.src.find("};", start)
        self.assertGreater(end, start, "找不到 multiTaskModule export 块结束")
        body = self.src[start:end]

        self.assertIn(
            "startTasksHealthCheck",
            body,
            "multiTaskModule export 必须含 startTasksHealthCheck，"
            "让 caller 可以稳定取到 API",
        )

    def test_module_exports_stop_health_check(self) -> None:
        start = self.src.find("window.multiTaskModule = {")
        end = self.src.find("};", start)
        body = self.src[start:end]

        self.assertIn(
            "stopTasksHealthCheck",
            body,
            "multiTaskModule export 必须含 stopTasksHealthCheck",
        )


class TestNoBareSetIntervalInsideInitFunction(unittest.TestCase):
    """``initMultiTaskSupport`` 函数体内不应再出现裸 ``setInterval`` 写法。

    历史代码就是在这里漏写 id 保存的；本测试锁住"未来若有人再次写
    裸 ``setInterval(..., 30000)`` 必须 fail" 的不变量。
    """

    @classmethod
    def setUpClass(cls) -> None:
        cls.src = MULTI_TASK_JS.read_text(encoding="utf-8")

    def test_init_function_has_no_unassigned_setinterval(self) -> None:
        # 锚点：``async function initMultiTaskSupport()``
        start = self.src.find("async function initMultiTaskSupport()")
        self.assertGreater(start, 0, "找不到 initMultiTaskSupport 函数定义")
        # 函数体大致到 ``\nfunction `` 或 ``\nasync function `` 或文件结束
        end_candidates: list[int] = []
        for marker in ("\nfunction ", "\nasync function ", "\n// =="):
            pos = self.src.find(marker, start + 1)
            if pos > 0:
                end_candidates.append(pos)
        end = min(end_candidates) if end_candidates else len(self.src)
        body = self.src[start:end]

        # 该函数体内不应再有任何形如 ``setInterval(`` 的调用；
        # 健康检查启动应统一走 ``startTasksHealthCheck()``。
        # 任务倒计时 setInterval 在别的函数（``setupCountdownTimer`` 等），
        # 不在本函数体内。
        bare_calls = re.findall(r"\bsetInterval\s*\(", body)
        self.assertEqual(
            len(bare_calls),
            0,
            "initMultiTaskSupport 函数体不应直接调用 setInterval；"
            f"实测找到 {len(bare_calls)} 处。健康检查须经 startTasksHealthCheck() "
            "启动，避免无 handle 的 interval leak。",
        )


if __name__ == "__main__":
    unittest.main()
