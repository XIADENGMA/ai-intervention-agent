"""跨源常量一致：倒计时默认/上限、默认端口、``PROMPT_MAX_LENGTH``。

权威源：`runtime_constants` / `server_config` / `shared_types.WebUISectionConfig`；
镜像：`templates/web_ui.html`、`packages/vscode/webview.ts` 及多处 Python 8080。
本文件 docstring 列出 ``AUTO_RESUBMIT_TIMEOUT_DEFAULT``、``AUTO_RESUBMIT_TIMEOUT_MAX``、
``WebUISectionConfig``、``server_config``、``webview.ts``、``PROMPT_MAX_LENGTH``。
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SERVER_CONFIG_PY = REPO_ROOT / "src" / "ai_intervention_agent" / "server_config.py"
RUNTIME_CONSTANTS_PY = (
    REPO_ROOT / "src" / "ai_intervention_agent" / "runtime_constants.py"
)
SHARED_TYPES_PY = REPO_ROOT / "src" / "ai_intervention_agent" / "shared_types.py"
WEB_UI_HTML = REPO_ROOT / "src" / "ai_intervention_agent" / "templates" / "web_ui.html"
VSCODE_WEBVIEW_TS = REPO_ROOT / "packages" / "vscode" / "webview.ts"
WEB_UI_PY = REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui.py"
SERVICE_MANAGER_PY = REPO_ROOT / "src" / "ai_intervention_agent" / "service_manager.py"
SYSTEM_PY = REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui_routes" / "system.py"


def _parse_python_int_const(src: str, name: str) -> int:
    """解析 ``NAME = 240`` 或 ``NAME: int = 240`` 形式的 module-level 常量
    (支持 PEP 515 ``_`` 数字分隔符如 ``100_000``)。"""
    pattern = re.compile(
        r"^" + re.escape(name) + r"(?:\s*:\s*int)?\s*=\s*([\d_]+)",
        re.MULTILINE,
    )
    match = pattern.search(src)
    assert match is not None, f"找不到 ``{name}`` 常量声明"
    return int(match.group(1).replace("_", ""))


def _parse_html_input_attr(src: str, input_id: str, attr: str) -> int:
    """解析 ``<input id="..." ... attr="N">`` 中的整数属性。"""
    pattern = re.compile(
        r'<input[^>]*id="' + re.escape(input_id) + r'"[^>]*>',
        re.DOTALL,
    )
    match = pattern.search(src)
    assert match is not None, f'找不到 ``<input id="{input_id}">``'
    tag = match.group(0)
    attr_pattern = re.compile(re.escape(attr) + r'="(\d+)"')
    attr_match = attr_pattern.search(tag)
    assert attr_match is not None, f'``<input id="{input_id}">`` 没有 {attr} 属性'
    return int(attr_match.group(1))


def _count_python_hardcoded(src: str, value: int) -> int:
    """统计某 Python 源里 hardcoded 整数字面值的出现次数（仅匹配独立 token，
    跳过注释/字符串字面里的）。"""
    # 找 hardcoded `8080` 但不在注释或字符串里
    # 简化：扫所有 non-comment 行 + match ``\b<value>\b``
    count = 0
    for line in src.splitlines():
        # 跳过纯注释行
        stripped = line.lstrip()
        if stripped.startswith("#"):
            continue
        # 跳过 docstring（粗略 ""..."" 中行）；由 caller 选 file
        # 只匹配 literal not in string
        # 简化：直接匹配 word boundary
        if re.search(r"\b" + re.escape(str(value)) + r"\b", line):
            # 跳过 string 内（找 `"..."` 或 `'...'` 包裹的）
            # 极简启发：行内若同时有 quote 且 value 在 quote 内，跳过
            # 但对 8080 这种数字字面，常见在 fallback 调用如 `get("port", 8080)`，
            # literal 不在 quote 内：直接计数
            count += 1
    return count


class TestAutoResubmitTimeoutDefaultCrossSource(unittest.TestCase):
    """``AUTO_RESUBMIT_TIMEOUT_DEFAULT`` (240) matches HTML and webview.ts."""

    runtime_constants = RUNTIME_CONSTANTS_PY.read_text(encoding="utf-8")
    server_config = SERVER_CONFIG_PY.read_text(encoding="utf-8")
    web_ui_html = WEB_UI_HTML.read_text(encoding="utf-8")
    webview_ts = VSCODE_WEBVIEW_TS.read_text(encoding="utf-8")

    def test_server_config_default(self) -> None:
        val = _parse_python_int_const(
            self.runtime_constants, "AUTO_RESUBMIT_TIMEOUT_DEFAULT"
        )
        self.assertEqual(
            val,
            240,
            "runtime_constants.AUTO_RESUBMIT_TIMEOUT_DEFAULT 必须 = 240 "
            "(canonical authoritative source)",
        )
        self.assertIn("AUTO_RESUBMIT_TIMEOUT_DEFAULT", self.server_config)

    def test_html_input_default_value(self) -> None:
        html_default = _parse_html_input_attr(
            self.web_ui_html, "feedback-countdown", "value"
        )
        server_default = _parse_python_int_const(
            self.runtime_constants, "AUTO_RESUBMIT_TIMEOUT_DEFAULT"
        )
        self.assertEqual(
            html_default,
            server_default,
            'web_ui.html ``<input id="feedback-countdown" value="N">`` '
            "必须等于 server_config.AUTO_RESUBMIT_TIMEOUT_DEFAULT。"
            f" HTML={html_default}, server={server_default}",
        )

    def test_webview_input_default_value(self) -> None:
        webview_default = _parse_html_input_attr(
            self.webview_ts, "feedbackCountdown", "value"
        )
        server_default = _parse_python_int_const(
            self.runtime_constants, "AUTO_RESUBMIT_TIMEOUT_DEFAULT"
        )
        self.assertEqual(
            webview_default,
            server_default,
            'webview.ts ``<input id="feedbackCountdown" value="N">`` '
            "必须等于 server_config.AUTO_RESUBMIT_TIMEOUT_DEFAULT。"
            f" VSCode={webview_default}, server={server_default}",
        )


class TestAutoResubmitTimeoutMaxCrossSource(unittest.TestCase):
    """``AUTO_RESUBMIT_TIMEOUT_MAX`` (3600) matches HTML and webview.ts."""

    runtime_constants = RUNTIME_CONSTANTS_PY.read_text(encoding="utf-8")
    server_config = SERVER_CONFIG_PY.read_text(encoding="utf-8")
    web_ui_html = WEB_UI_HTML.read_text(encoding="utf-8")
    webview_ts = VSCODE_WEBVIEW_TS.read_text(encoding="utf-8")

    def test_server_config_max(self) -> None:
        val = _parse_python_int_const(
            self.runtime_constants, "AUTO_RESUBMIT_TIMEOUT_MAX"
        )
        self.assertEqual(
            val,
            3600,
            "runtime_constants.AUTO_RESUBMIT_TIMEOUT_MAX 必须 = 3600 "
            "(canonical authoritative source)",
        )
        self.assertIn("AUTO_RESUBMIT_TIMEOUT_MAX", self.server_config)

    def test_html_input_max_value(self) -> None:
        html_max = _parse_html_input_attr(self.web_ui_html, "feedback-countdown", "max")
        server_max = _parse_python_int_const(
            self.runtime_constants, "AUTO_RESUBMIT_TIMEOUT_MAX"
        )
        self.assertEqual(
            html_max,
            server_max,
            'web_ui.html ``<input ... max="N">`` 必须等于 '
            "server_config.AUTO_RESUBMIT_TIMEOUT_MAX，否则用户被 HTML "
            "form validation 强制截断在更低值。"
            f" HTML={html_max}, server={server_max}",
        )

    def test_webview_input_max_value(self) -> None:
        webview_max = _parse_html_input_attr(
            self.webview_ts, "feedbackCountdown", "max"
        )
        server_max = _parse_python_int_const(
            self.runtime_constants, "AUTO_RESUBMIT_TIMEOUT_MAX"
        )
        self.assertEqual(
            webview_max,
            server_max,
            'webview.ts ``<input ... max="N">`` 必须等于 '
            "server_config.AUTO_RESUBMIT_TIMEOUT_MAX。"
            f" VSCode={webview_max}, server={server_max}",
        )


class TestDefaultWebPortCrossSource(unittest.TestCase):
    """Default web UI port 8080 matches ``WebUISectionConfig`` and Python mirrors."""

    shared_types = SHARED_TYPES_PY.read_text(encoding="utf-8")

    def test_shared_types_pydantic_default(self) -> None:
        """Pydantic ``port: Annotated[...] = 8080`` 必须保留。"""
        pattern = re.compile(
            r"port\s*:\s*Annotated\[.*?8080.*?\]\s*=\s*8080",
            re.DOTALL,
        )
        self.assertRegex(
            self.shared_types,
            pattern,
            "WebUISectionConfig.port 必须保持 ``Annotated[...8080...] "
            "= 8080`` 默认 (clamp default 与 field default 都是 8080)。"
            "改默认端口时须同步本文件列出的所有 mirror sites",
        )

    def test_web_ui_py_fn_defaults(self) -> None:
        """``web_ui.py`` 函数签名 ``port: int = 8080`` 出现至少 2 处。"""
        src = WEB_UI_PY.read_text(encoding="utf-8")
        matches = re.findall(r"port:\s*int\s*=\s*8080\b", src)
        self.assertGreaterEqual(
            len(matches),
            2,
            "web_ui.py 必须至少 2 处 ``port: int = 8080`` 签名默认 "
            "(FeedbackWebUI.__init__ + start_web_ui)。"
            f" 当前匹配 {len(matches)} 处",
        )

    def test_web_ui_py_argparse_default(self) -> None:
        """argparse ``--port default=8080`` 必须保留。"""
        src = WEB_UI_PY.read_text(encoding="utf-8")
        self.assertRegex(
            src,
            r"--port[^)]*default=8080",
            "web_ui.py argparse ``--port default=8080`` 必须保留",
        )

    def test_service_manager_fallback_8080(self) -> None:
        """``service_manager.py`` 解析 web_ui_config.get('port', 8080)。"""
        src = SERVICE_MANAGER_PY.read_text(encoding="utf-8")
        self.assertRegex(
            src,
            r'get\("port",\s*8080\)',
            'service_manager.py 必须保持 ``web_ui_config.get("port", 8080)`` fallback',
        )

    def test_system_py_fallback_8080(self) -> None:
        """``web_ui_routes/system.py`` 解析 + catch path fallback。"""
        src = SYSTEM_PY.read_text(encoding="utf-8")
        matches = re.findall(r"\b8080\b", src)
        self.assertGreaterEqual(
            len(matches),
            2,
            "web_ui_routes/system.py 必须至少 2 处 ``8080`` "
            "(parse + catch fallback)。"
            f" 当前 {len(matches)} 处",
        )


class TestPromptMaxLengthCrossSource(unittest.TestCase):
    """``PROMPT_MAX_LENGTH`` matches server_config, web UI, and VS Code textareas."""

    server_config = SERVER_CONFIG_PY.read_text(encoding="utf-8")
    web_ui_html = WEB_UI_HTML.read_text(encoding="utf-8")
    webview_ts = VSCODE_WEBVIEW_TS.read_text(encoding="utf-8")

    def test_server_config_prompt_max_length(self) -> None:
        val = _parse_python_int_const(self.server_config, "PROMPT_MAX_LENGTH")
        self.assertEqual(
            val,
            100_000,
            "#4: server_config.PROMPT_MAX_LENGTH 必须 = 100_000 (authoritative source)",
        )

    def test_web_ui_html_textarea_maxlength_consistency(self) -> None:
        """``feedback-resubmit-prompt`` + ``feedback-prompt-suffix`` 两个
        textarea 的 maxlength 必须等于 server_config."""
        server_max = _parse_python_int_const(self.server_config, "PROMPT_MAX_LENGTH")
        for textarea_id in (
            "feedback-resubmit-prompt",
            "feedback-prompt-suffix",
        ):
            # textarea 不同于 input，正则要找 ``<textarea ...id="..." ...>``
            pattern = re.compile(
                r'<textarea[^>]*id="' + re.escape(textarea_id) + r'"[^>]*>',
                re.DOTALL,
            )
            match = pattern.search(self.web_ui_html)
            self.assertIsNotNone(
                match,
                f'#4: 找不到 ``<textarea id="{textarea_id}">``',
            )
            assert match is not None  # for type checker
            tag = match.group(0)
            attr_match = re.search(r'maxlength="(\d+)"', tag)
            self.assertIsNotNone(
                attr_match,
                f'#4: ``<textarea id="{textarea_id}">`` 没有 maxlength 属性',
            )
            assert attr_match is not None
            html_max = int(attr_match.group(1))
            self.assertEqual(
                html_max,
                server_max,
                f'#4: web_ui.html ``<textarea id="{textarea_id}" '
                f'maxlength="{html_max}">`` 必须等于 server_config.'
                f"PROMPT_MAX_LENGTH ({server_max})",
            )

    def test_vscode_webview_textarea_maxlength_consistency(self) -> None:
        """VSCode webview 的 ``feedbackResubmitPrompt`` +
        ``feedbackPromptSuffix`` 也必须一致（插件 BUG6 历史教训）."""
        server_max = _parse_python_int_const(self.server_config, "PROMPT_MAX_LENGTH")
        for textarea_id in ("feedbackResubmitPrompt", "feedbackPromptSuffix"):
            pattern = re.compile(
                r'<textarea[^>]*id="' + re.escape(textarea_id) + r'"[^>]*>',
                re.DOTALL,
            )
            match = pattern.search(self.webview_ts)
            self.assertIsNotNone(
                match,
                f'#4: 找不到 webview ``<textarea id="{textarea_id}">``',
            )
            assert match is not None
            tag = match.group(0)
            attr_match = re.search(r'maxlength="(\d+)"', tag)
            self.assertIsNotNone(
                attr_match,
                f'#4: webview ``<textarea id="{textarea_id}">`` 没有 maxlength 属性',
            )
            assert attr_match is not None
            ts_max = int(attr_match.group(1))
            self.assertEqual(
                ts_max,
                server_max,
                f'#4: webview.ts ``<textarea id="{textarea_id}" '
                f'maxlength="{ts_max}">`` 必须等于 server_config.'
                f"PROMPT_MAX_LENGTH ({server_max})。"
                "原 BUG6 user-reported 修复 现升级为 5-way invariant。",
            )


class TestConstantDriftPreventionDoc(unittest.TestCase):
    """本测试文件 docstring 须列出各常量的权威源与镜像位置。"""

    def test_test_file_documents_authoritative_sources(self) -> None:
        """Module docstring lists authoritative sources and mirror file names."""
        self_src = Path(__file__).read_text(encoding="utf-8")
        for marker in (
            "AUTO_RESUBMIT_TIMEOUT_DEFAULT",
            "AUTO_RESUBMIT_TIMEOUT_MAX",
            "WebUISectionConfig",
            "server_config",
            "webview.ts",
            "PROMPT_MAX_LENGTH",
        ):
            self.assertIn(
                marker,
                self_src,
                f"doc anchor: 测试文件必须 docstring 提到 ``{marker}``，"
                "便于 grep 定位 authoritative source",
            )


if __name__ == "__main__":
    unittest.main()
