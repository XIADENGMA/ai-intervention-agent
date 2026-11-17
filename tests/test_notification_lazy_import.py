"""``notification.py`` 懒加载：``import web_ui`` 不得 eager 拉通知栈。

顶层用 ``find_spec`` 设 ``NOTIFICATION_AVAILABLE``；路由函数体内再 import
``notification_manager`` / ``notification_providers``。高频轮询/SSE 路径不触碰通知。

子进程内验证 cold-start；本进程已 import 过通知模块，单进程检查无效。
"""

from __future__ import annotations

import ast
import subprocess
import sys
import unittest
from pathlib import Path

PROJECT_ROOT = Path(__file__).resolve().parent.parent


def calls_in(source: str, function: str) -> set[str]:
    """AST 列出名为 ``function`` 的函数体内的调用（含嵌套函数）。

    OpenAPI docstring 很长，字符切片不可靠；语法树只计真实调用，不计注释或 docstring 提及。
    """
    found = [
        node
        for node in ast.walk(ast.parse(source))
        if isinstance(node, ast.FunctionDef) and node.name == function
    ]
    if len(found) != 1:
        raise AssertionError(f"expected one def {function}, found {len(found)}")
    names: set[str] = set()
    for node in ast.walk(found[0]):
        if isinstance(node, ast.Call):
            if isinstance(node.func, ast.Name):
                names.add(node.func.id)
            elif isinstance(node.func, ast.Attribute):
                names.add(node.func.attr)
    return names


# ═══════════════════════════════════════════════════════════════════════════
# 1. 解耦不变量：fresh interpreter 子进程独立验证
# ═══════════════════════════════════════════════════════════════════════════
class TestImportDecoupling(unittest.TestCase):
    """fresh interpreter 中 import web_ui_routes.notification 不应触发 notification_manager / notification_providers / httpx 加载"""

    def _run_in_subprocess(self, code: str) -> str:
        result = subprocess.run(
            [sys.executable, "-c", code],
            cwd=str(PROJECT_ROOT),
            capture_output=True,
            text=True,
            check=True,
            timeout=30,
        )
        return result.stdout.strip()

    def test_loading_notification_route_does_not_load_notification_manager(
        self,
    ) -> None:
        out = self._run_in_subprocess(
            "import sys\n"
            "from ai_intervention_agent.web_ui_routes import notification  # noqa: F401\n"
            "print('LOADED' if 'ai_intervention_agent.notification_manager' in sys.modules else 'NOT_LOADED')\n"
        )
        last = out.splitlines()[-1] if out else ""
        self.assertEqual(
            last,
            "NOT_LOADED",
            "import web_ui_routes.notification 不应触发 notification_manager 加载"
            "（lazy 化用于节省约 ~43ms 启动时间）",
        )

    def test_loading_notification_route_does_not_load_notification_providers(
        self,
    ) -> None:
        out = self._run_in_subprocess(
            "import sys\n"
            "from ai_intervention_agent.web_ui_routes import notification  # noqa: F401\n"
            "print('LOADED' if 'ai_intervention_agent.notification_providers' in sys.modules else 'NOT_LOADED')\n"
        )
        last = out.splitlines()[-1] if out else ""
        self.assertEqual(
            last,
            "NOT_LOADED",
            "import web_ui_routes.notification 不应触发 notification_providers 加载",
        )

    def test_loading_notification_route_does_not_load_httpx(self) -> None:
        """import ``web_ui`` 不得加载 ``httpx``（经 notification_providers 拖入）。"""
        out = self._run_in_subprocess(
            "import sys\n"
            "from ai_intervention_agent.web_ui_routes import notification  # noqa: F401\n"
            "print('LOADED' if 'httpx' in sys.modules else 'NOT_LOADED')\n"
        )
        last = out.splitlines()[-1] if out else ""
        self.assertEqual(
            last,
            "NOT_LOADED",
            "import web_ui_routes.notification 不应触发 httpx 加载——后者是"
            "通知模块依赖链中最重的单点（含 httpcore / connection_pool / rich.console）",
        )

    def test_loading_notification_providers_does_not_load_httpx(self) -> None:
        """导入 provider 模块本身不应加载 httpx；只有 Bark provider 首次使用才需要。"""
        out = self._run_in_subprocess(
            "import sys\n"
            "import ai_intervention_agent.notification_providers  # noqa: F401\n"
            "print('LOADED' if 'httpx' in sys.modules else 'NOT_LOADED')\n"
        )
        last = out.splitlines()[-1] if out else ""
        self.assertEqual(
            last,
            "NOT_LOADED",
            "import ai_intervention_agent.notification_providers 不应立刻加载 httpx；Web/Sound/System "
            "provider 不需要 HTTP transport，Bark 首次使用时再加载即可",
        )

    def test_bark_provider_first_use_loads_httpx(self) -> None:
        """访问 Bark provider 的 HTTP transport 时才真正加载 httpx。"""
        out = self._run_in_subprocess(
            "import sys\n"
            "from ai_intervention_agent.notification_manager import NotificationConfig\n"
            "from ai_intervention_agent.notification_providers import BarkNotificationProvider\n"
            "before = 'httpx' in sys.modules\n"
            "provider = BarkNotificationProvider(NotificationConfig())\n"
            "after = 'httpx' in sys.modules\n"
            "provider.close()\n"
            "print(f'BEFORE={before} AFTER={after}')\n"
        )
        last = out.splitlines()[-1] if out else ""
        self.assertEqual(last, "BEFORE=False AFTER=True")

    def test_loading_full_web_ui_does_not_load_notification_manager(self) -> None:
        """端到端验证：完整 import web_ui 也不应触发通知模块加载"""
        out = self._run_in_subprocess(
            "import sys\n"
            "import ai_intervention_agent.web_ui  # noqa: F401\n"
            "print('LOADED' if 'ai_intervention_agent.notification_manager' in sys.modules else 'NOT_LOADED')\n"
        )
        last = out.splitlines()[-1] if out else ""
        self.assertEqual(
            last,
            "NOT_LOADED",
            "import ai_intervention_agent.web_ui 不应触发 notification_manager 加载——这是 Web UI 子进程"
            "cold-start 节省 ~36ms（实测中位数）的端到端验证",
        )


# ═══════════════════════════════════════════════════════════════════════════
# 2. NOTIFICATION_AVAILABLE 探测正确性
# ═══════════════════════════════════════════════════════════════════════════
class TestNotificationAvailableDetection(unittest.TestCase):
    """find_spec 探测必须在不加载模块的前提下正确返回 True/False"""

    def test_notification_available_is_true_in_dev_environment(self) -> None:
        from ai_intervention_agent.web_ui_routes.notification import (
            NOTIFICATION_AVAILABLE,
        )

        self.assertTrue(
            NOTIFICATION_AVAILABLE,
            "标准开发环境下 notification_manager + notification_providers"
            "都可发现，NOTIFICATION_AVAILABLE 必须为 True",
        )

    def test_find_spec_does_not_load_module(self) -> None:
        """find_spec 仅扫 sys.path，不执行模块顶层；在 fresh interpreter 中验证。"""
        result = subprocess.run(
            [
                sys.executable,
                "-c",
                "import sys\n"
                "from importlib.util import find_spec\n"
                "spec = find_spec('ai_intervention_agent.notification_manager')\n"
                "loaded = 'ai_intervention_agent.notification_manager' in sys.modules\n"
                "print(f'spec={spec is not None} loaded={loaded}')\n",
            ],
            cwd=str(PROJECT_ROOT),
            capture_output=True,
            text=True,
            check=True,
            timeout=30,
        )
        last = result.stdout.strip().splitlines()[-1]
        self.assertEqual(
            last,
            "spec=True loaded=False",
            "find_spec 必须能找到模块但不触发加载（lazy import 契约）",
        )


# ═══════════════════════════════════════════════════════════════════════════
# 3. 行为零回归：NOTIFICATION_AVAILABLE=False 路径仍 graceful
# ═══════════════════════════════════════════════════════════════════════════
class TestGracefulDegradationParity(unittest.TestCase):
    """通知模块不可用时各路由必须仍能正确响应（不抛 NameError）

    实现细节：路由处理函数中 ``if not NOTIFICATION_AVAILABLE:`` 是闭包查找
    ``web_ui_routes.notification`` 模块的全局变量，所以测试要在 ``client.post``
    调用期间保持 patch 生效；不能在 setup 时 patch 完就退出 with 块。
    """

    @classmethod
    def setUpClass(cls) -> None:
        from ai_intervention_agent.web_ui import WebFeedbackUI

        cls._ui = WebFeedbackUI(
            prompt="lazy-import-test",
            predefined_options=["A", "B"],
            task_id="r20-10-test",
            port=18999,
        )
        cls._client = cls._ui.app.test_client()
        # 持有模块对象以便测试中临时翻转 NOTIFICATION_AVAILABLE
        cls._notif_module = __import__(
            "ai_intervention_agent.web_ui_routes.notification",
            fromlist=["NOTIFICATION_AVAILABLE"],
        )

    def _set_notification_available(self, value: bool) -> bool:
        """临时翻转 NOTIFICATION_AVAILABLE，返回原值供 finally 恢复用。

        ty 类型检查器对 ``ModuleType.NOTIFICATION_AVAILABLE`` 的赋值发出
        ``invalid-assignment`` 警告（因为 ModuleType 没有静态 attribute schema）；
        通过 ``# type: ignore[invalid-assignment]`` 显式标注我们知道这是动态
        模块属性翻转是 Python 测试隔离的合法手段。
        """
        original = bool(self._notif_module.NOTIFICATION_AVAILABLE)
        self._notif_module.NOTIFICATION_AVAILABLE = value  # ty: ignore[unresolved-attribute]
        return original

    def _restore_notification_available(self, value: bool) -> None:
        self._notif_module.NOTIFICATION_AVAILABLE = value  # ty: ignore[unresolved-attribute]

    def test_test_bark_returns_500_when_notification_unavailable(self) -> None:
        original = self._set_notification_available(False)
        try:
            rv = self._client.post("/api/test-bark", json={"bark_device_key": "abc"})
            self.assertEqual(
                rv.status_code,
                500,
                "NOTIFICATION_AVAILABLE=False 时 /api/test-bark 必须返回 500"
                "（contract 是 ImportError → 500），不能因 lazy import 顺序错位"
                "而冒出 NameError 等内部异常",
            )
            body = rv.get_json()
            self.assertEqual(body["status"], "error")
        finally:
            self._restore_notification_available(original)

    def test_notify_new_tasks_returns_skipped_when_notification_unavailable(
        self,
    ) -> None:
        original = self._set_notification_available(False)
        try:
            rv = self._client.post(
                "/api/notify-new-tasks", json={"taskIds": ["t1"], "count": 1}
            )
            self.assertEqual(rv.status_code, 200)
            body = rv.get_json()
            self.assertEqual(
                body["status"],
                "skipped",
                "NOTIFICATION_AVAILABLE=False 时该端点必须 graceful skip"
                "（注释里明确说外部第三方客户端兼容保留）",
            )
        finally:
            self._restore_notification_available(original)

    def test_update_notification_config_returns_500_when_notification_unavailable(
        self,
    ) -> None:
        original = self._set_notification_available(False)
        try:
            rv = self._client.post(
                "/api/update-notification-config", json={"enabled": True}
            )
            self.assertEqual(
                rv.status_code,
                500,
                "NOTIFICATION_AVAILABLE=False 时配置写入必须 graceful 失败",
            )
        finally:
            self._restore_notification_available(original)


# ═══════════════════════════════════════════════════════════════════════════
# 4. 源文本不变量：禁止把 lazy 化"复原"成顶层 eager import
# ═══════════════════════════════════════════════════════════════════════════
class TestSourceTextInvariants(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.src = (
            PROJECT_ROOT
            / "src"
            / "ai_intervention_agent"
            / "web_ui_routes"
            / "notification.py"
        ).read_text(encoding="utf-8")

    def test_no_module_level_notification_manager_import(self) -> None:
        """source-text 层禁止把 notification_manager 拖回模块顶部 eager import"""
        # 顶层 import 形式：行首 from / 行首 import（防止 docstring 里的字串误判）
        for forbidden in (
            "\nfrom ai_intervention_agent.notification_manager import",
            "\nimport ai_intervention_agent.notification_manager",
        ):
            # 容忍 docstring 里出现的提示文本（比如开头的"注意"段落），仅检查
            # 是否存在带前导换行 + 行首关键字的真实 Python 顶层 import 语句。
            # 这里通过简单子串检查就能过滤；docstring 内的叙述都带缩进或不在行首。
            self.assertNotIn(
                forbidden,
                self.src,
                f"web_ui_routes/notification.py 不允许 {forbidden!r}；"
                "顶层 import 会破坏 lazy 化并拖慢启动（约 ~43ms）",
            )

    def test_no_module_level_notification_providers_import(self) -> None:
        for forbidden in (
            "\nfrom ai_intervention_agent.notification_providers import",
            "\nimport ai_intervention_agent.notification_providers",
        ):
            self.assertNotIn(
                forbidden,
                self.src,
                f"web_ui_routes/notification.py 不允许 {forbidden!r}——"
                "这会重新拖入 httpx ~22ms 启动延迟",
            )

    def test_has_find_spec_detection(self) -> None:
        """顶层必须用 find_spec 探测，而非 try-import"""
        self.assertIn(
            "from importlib.util import find_spec",
            self.src,
            "web_ui_routes/notification.py 必须使用 find_spec 探测可用性",
        )
        self.assertIn(
            'find_spec("ai_intervention_agent.notification_manager")',
            self.src,
            "find_spec 必须探测 ai_intervention_agent.notification_manager",
        )
        self.assertIn(
            'find_spec("ai_intervention_agent.notification_providers")',
            self.src,
            "find_spec 必须探测 ai_intervention_agent.notification_providers",
        )

    def test_notification_available_constant_exists(self) -> None:
        """探测结果必须暴露给 4 个使用路由（NOTIFICATION_AVAILABLE 是 contract）"""
        self.assertIn(
            "NOTIFICATION_AVAILABLE = (",
            self.src,
            "NOTIFICATION_AVAILABLE 必须保留作为 graceful degradation 契约",
        )

    def test_first_touch_hoist_helpers_exist(self) -> None:
        """first-touch hoist 模式：必须有 _ensure_notification_loaded /
        _ensure_bark_provider_loaded 两个 helper 函数"""
        self.assertIn(
            "def _ensure_notification_loaded(",
            self.src,
            "_ensure_notification_loaded helper 必须存在（first-touch hoist，"
            "mock-friendly 延迟加载）",
        )
        self.assertIn(
            "def _ensure_bark_provider_loaded(",
            self.src,
            "_ensure_bark_provider_loaded helper 必须存在",
        )

    def test_module_level_placeholders_exist(self) -> None:
        """模块顶层必须有 5 个 None 占位（mock.patch 兼容性 + first-touch hoist 起点）"""
        for placeholder in (
            "notification_manager: Any = None",
            "NotificationEvent: Any = None",
            "NotificationTrigger: Any = None",
            "NotificationType: Any = None",
            "BarkNotificationProvider: Any = None",
        ):
            self.assertIn(
                placeholder,
                self.src,
                f"模块顶层必须有占位 {placeholder!r}——这是 mock.patch 能找到 "
                "attribute 的前提（否则 @patch 抛 AttributeError）",
            )

    def test_lazy_load_in_test_bark_route(self) -> None:
        """test_bark_notification 函数体内必须调用 _ensure_*_loaded()"""
        called = calls_in(self.src, "test_bark_notification")
        self.assertIn(
            "_ensure_notification_loaded",
            called,
            "test_bark_notification 函数体内必须调用 _ensure_notification_loaded()"
            " 触发 first-touch hoist",
        )
        self.assertIn(
            "_ensure_bark_provider_loaded",
            called,
            "test_bark_notification 函数体内必须调用 _ensure_bark_provider_loaded()"
            " 触发 BarkNotificationProvider first-touch hoist",
        )

    def test_lazy_load_in_notify_new_tasks_route(self) -> None:
        self.assertIn(
            "_ensure_notification_loaded",
            calls_in(self.src, "notify_new_tasks"),
            "notify_new_tasks 函数体内必须调用 _ensure_notification_loaded()",
        )

    def test_lazy_load_in_update_notification_config_route(self) -> None:
        self.assertIn(
            "_ensure_notification_loaded",
            calls_in(self.src, "update_notification_config"),
            "update_notification_config 函数体内必须调用 _ensure_notification_loaded()",
        )


class TestTheCallScanReadsCallsNotText(unittest.TestCase):
    """``calls_in`` answers "is it called", not "does the text after the def mention it"."""

    def test_a_call_in_the_body_is_found(self) -> None:
        source = (
            "def route():\n    _ensure_notification_loaded()\n    self.helper.run()\n"
        )
        self.assertEqual(
            calls_in(source, "route"), {"_ensure_notification_loaded", "run"}
        )

    def test_a_call_only_the_docstring_mentions_is_not(self) -> None:
        source = (
            "def route():\n"
            '    """Call _ensure_notification_loaded() first."""\n'
            "    return 1\n"
        )
        self.assertEqual(calls_in(source, "route"), set())

    def test_a_call_far_behind_a_long_docstring_is_found(self) -> None:
        docs = "documented key\n" * 5000
        source = f'def route():\n    """{docs}"""\n    _ensure_notification_loaded()\n'
        self.assertGreater(source.index("_ensure_notification_loaded"), 50_000)
        self.assertEqual(calls_in(source, "route"), {"_ensure_notification_loaded"})

    def test_a_call_in_a_nested_function_is_found(self) -> None:
        source = "def route():\n    def inner():\n        load()\n    return inner\n"
        self.assertEqual(calls_in(source, "route"), {"load"})

    def test_a_missing_or_duplicated_function_is_an_error(self) -> None:
        with self.assertRaises(AssertionError):
            calls_in("def other():\n    pass\n", "route")
        with self.assertRaises(AssertionError):
            calls_in("def route():\n    pass\n\ndef route():\n    pass\n", "route")


# ═══════════════════════════════════════════════════════════════════════════
# 5. lazy import 缓存语义：首次触发后 sys.modules 复用
# ═══════════════════════════════════════════════════════════════════════════
class TestLazyImportCachingSemantics(unittest.TestCase):
    """Python 自带 sys.modules 缓存即可；本测试只验证 contract 不被破坏。"""

    def test_first_test_bark_call_loads_notification_manager(self) -> None:
        """通过 fresh interpreter 验证：调用 /api/test-bark 后 notification_manager 进入 sys.modules"""
        result = subprocess.run(
            [
                sys.executable,
                "-c",
                "import sys\n"
                "from ai_intervention_agent import web_ui\n"
                "before = 'ai_intervention_agent.notification_manager' in sys.modules\n"
                "ui = web_ui.WebFeedbackUI(prompt='lazy-test', task_id='lazy-test', port=18998)\n"
                "client = ui.app.test_client()\n"
                "rv = client.post('/api/test-bark', json={'bark_device_key': 'fake-key-for-test'})\n"
                "after = 'ai_intervention_agent.notification_manager' in sys.modules\n"
                "print(f'BEFORE={before} AFTER={after}')\n",
            ],
            cwd=str(PROJECT_ROOT),
            capture_output=True,
            text=True,
            timeout=60,
        )
        self.assertEqual(
            result.returncode,
            0,
            f"subprocess 执行失败：stdout={result.stdout!r} stderr={result.stderr!r}",
        )
        last = result.stdout.strip().splitlines()[-1]
        self.assertEqual(
            last,
            "BEFORE=False AFTER=True",
            "调用 /api/test-bark 之前 notification_manager 不在 sys.modules"
            "（lazy 还没触发），调用之后必须在 sys.modules（lazy import 真的执行了）",
        )


if __name__ == "__main__":
    unittest.main()
