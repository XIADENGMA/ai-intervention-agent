"""``server_config._lazy_mcp_types`` 延迟加载 ``mcp.types``。

``import server_config`` 不应 eager import ``mcp.types``；首次 MCP 响应构建时再加载。
单例缓存；运行时输出与源文本约束（无顶层 import、保留 lazy loader、PEP 563）。
"""

from __future__ import annotations

import subprocess
import sys
import unittest
from pathlib import Path

PROJECT_ROOT = Path(__file__).resolve().parent.parent


# 1. 解耦：子进程里 import 不加载 mcp.types
class TestImportDecoupling(unittest.TestCase):
    """fresh interpreter 中 server_config / task_queue 不应触发 mcp.types 加载"""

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

    def test_loading_server_config_does_not_load_mcp_types(self) -> None:
        out = self._run_in_subprocess(
            "import sys\n"
            "import ai_intervention_agent.server_config  # noqa: F401\n"
            "print('LOADED' if 'mcp.types' in sys.modules else 'NOT_LOADED')\n"
        )
        last = out.splitlines()[-1] if out else ""
        self.assertEqual(
            last,
            "NOT_LOADED",
            "import ai_intervention_agent.server_config 不应触发 mcp.types 加载",
        )

    def test_loading_task_queue_does_not_load_mcp_types(self) -> None:
        out = self._run_in_subprocess(
            "import sys\n"
            "import ai_intervention_agent.task_queue  # noqa: F401\n"
            "print('LOADED' if 'mcp.types' in sys.modules else 'NOT_LOADED')\n"
        )
        last = out.splitlines()[-1] if out else ""
        self.assertEqual(
            last,
            "NOT_LOADED",
            "import ai_intervention_agent.task_queue 不应触发 mcp.types 加载——这是 web_ui 子进程"
            "启动延迟节省的核心",
        )

    def test_first_call_to_parse_response_does_load_mcp_types(self) -> None:
        """lazy load 必须真的发生：调用 parse_structured_response 后 mcp.types 进入 sys.modules"""
        out = self._run_in_subprocess(
            "import sys\n"
            "from ai_intervention_agent import server_config\n"
            "before = 'mcp.types' in sys.modules\n"
            "result = server_config.parse_structured_response("
            "{'user_input': 'hi', 'selected_options': ['x']})\n"
            "after = 'mcp.types' in sys.modules\n"
            "print(f'BEFORE={before} AFTER={after} ITEMS={len(result)}')\n"
        )
        last = out.splitlines()[-1] if out else ""
        self.assertEqual(
            last,
            "BEFORE=False AFTER=True ITEMS=1",
            f"调用 parse_structured_response 后 mcp.types 必须被加载，且返回 1 个 item，实际：{out!r}",
        )


# 2. Lazy loader 缓存
class TestLazyLoaderCache(unittest.TestCase):
    def test_repeated_calls_return_same_object(self) -> None:
        from ai_intervention_agent.server_config import _lazy_mcp_types

        a = _lazy_mcp_types()
        b = _lazy_mcp_types()
        c = _lazy_mcp_types()
        self.assertIs(a, b, "lazy loader 必须缓存为单例")
        self.assertIs(b, c)

    def test_returned_module_has_required_attributes(self) -> None:
        from ai_intervention_agent.server_config import _lazy_mcp_types

        types_mod = _lazy_mcp_types()
        for attr_name in ("TextContent", "ImageContent", "ContentBlock"):
            self.assertTrue(
                hasattr(types_mod, attr_name),
                f"_lazy_mcp_types() 返回的模块缺少 {attr_name}—— "
                f"上游 mcp 库可能改了 API",
            )


# 3. 运行时行为
class TestRuntimeBehaviorParity(unittest.TestCase):
    def test_parse_structured_response_returns_list_with_text_content(self) -> None:
        from ai_intervention_agent.server_config import (
            _lazy_mcp_types,
            parse_structured_response,
        )

        result = parse_structured_response(
            {"user_input": "hello", "selected_options": ["A", "B"]}
        )
        self.assertIsInstance(result, list)
        self.assertEqual(len(result), 1, "纯文本输入应只产 1 个 TextContent")
        text_cls = _lazy_mcp_types().TextContent
        first = result[0]
        # ``isinstance(first, text_cls)`` 是运行时缩窄；ty 不会跟踪动态 class
        # 解析，所以再追加一层 ``assert isinstance`` 让静态类型推断把
        # ``first`` narrow 到 ``TextContent``，避免后续 ``.text`` 访问出现
        # ``possibly-missing-attribute`` warning。
        from mcp.types import TextContent

        self.assertIsInstance(first, text_cls)
        assert isinstance(first, TextContent)
        self.assertEqual(first.type, "text")
        self.assertIn("hello", first.text)
        self.assertIn("A", first.text)

    def test_make_resubmit_response_as_mcp_returns_list_of_textcontent(self) -> None:
        from ai_intervention_agent.server_config import (
            _lazy_mcp_types,
            _make_resubmit_response,
        )

        result = _make_resubmit_response(as_mcp=True)
        self.assertIsInstance(result, list)
        self.assertEqual(len(result), 1)
        text_cls = _lazy_mcp_types().TextContent
        self.assertIsInstance(result[0], text_cls)

    def test_make_resubmit_response_as_dict_returns_plain_dict(self) -> None:
        from ai_intervention_agent.server_config import _make_resubmit_response

        result = _make_resubmit_response(as_mcp=False)
        self.assertIsInstance(result, dict)
        self.assertIn("text", result)


# 4. 源文本
class TestSourceTextInvariants(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.src = (
            PROJECT_ROOT / "src" / "ai_intervention_agent" / "server_config.py"
        ).read_text(encoding="utf-8")

    def test_no_module_level_mcp_types_import(self) -> None:
        """source-text 层禁止把 mcp.types 拖回模块顶部 eager import"""
        for forbidden in (
            "\nfrom mcp.types import",
            "\nimport mcp.types",
        ):
            self.assertNotIn(
                forbidden,
                self.src,
                f"server_config.py 不允许 {forbidden!r}；这会破坏 lazy 导入。",
            )

    def test_has_future_annotations(self) -> None:
        """PEP 563 是 lazy 化的前提（让类型注解延迟求值）"""
        self.assertIn(
            "from __future__ import annotations",
            self.src,
            "server_config.py 必须开启 PEP 563（注解延迟求值），"
            "否则 list[ContentBlock] 等注解会在 import 时尝试解析名字而失败",
        )

    def test_has_type_checking_gated_import(self) -> None:
        """TYPE_CHECKING 块下的 mcp.types import 是给类型检查器看的"""
        self.assertIn("if TYPE_CHECKING:", self.src)
        # 确认有 mcp.types 的 TYPE_CHECKING import（多空格容忍）
        self.assertTrue(
            "from mcp.types import" in self.src,
            "server_config.py 必须保留 TYPE_CHECKING 块下的 mcp.types import"
            "（供 mypy / IDE 解析签名）",
        )

    def test_lazy_loader_function_exists(self) -> None:
        self.assertIn("def _lazy_mcp_types(", self.src)
        self.assertIn("_mcp_types_module", self.src)


# 5. 类型注解（PEP 563）
class TestAnnotationCompatibility(unittest.TestCase):
    def test_annotations_are_strings_after_pep563(self) -> None:
        """PEP 563 后所有注解都应该是字符串形式"""
        from ai_intervention_agent.server_config import parse_structured_response

        annotations = parse_structured_response.__annotations__
        self.assertIn("return", annotations)
        return_ann = annotations["return"]
        self.assertIsInstance(
            return_ann,
            str,
            "PEP 563 启用后函数注解必须是字符串形式（延迟求值）",
        )
        self.assertIn("ContentBlock", return_ann)


if __name__ == "__main__":
    unittest.main()
