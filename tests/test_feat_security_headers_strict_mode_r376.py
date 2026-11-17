"""``web_ui_security.add_security_headers`` 必须为生产响应设置固定的一组安全头。

含 CSP（nonce）、``X-Frame-Options: DENY``、``nosniff``、``X-XSS-Protection: 0``、
``Referrer-Policy: strict-origin-when-cross-origin``、``COOP: same-origin``、
``Permissions-Policy``（至少禁用 geolocation/camera/microphone/payment/usb）。

源文本与 Flask test_client 响应都要匹配；删头或弱化值应让 CI 失败。
"""

from __future__ import annotations

import ast
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
SECURITY_PY = REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui_security.py"

# 必需 header → 期望 substring（None 表示只要求 header 出现，不锁值）
REQUIRED_HEADERS: dict[str, str | None] = {
    "Content-Security-Policy": None,  # 复杂值，另有 CSP/nonce 专项测试
    "X-Frame-Options": "DENY",
    "X-Content-Type-Options": "nosniff",
    "X-XSS-Protection": "0",
    "Referrer-Policy": "strict-origin-when-cross-origin",
    "Cross-Origin-Opener-Policy": "same-origin",
    "Permissions-Policy": "geolocation=()",  # 至少 geolocation 显式禁用
}


def _get_add_security_headers_body() -> str:
    """提取 ``add_security_headers`` 函数体源码 (AST unparse)。"""
    text = SECURITY_PY.read_text(encoding="utf-8")
    tree = ast.parse(text)
    for node in ast.walk(tree):
        if isinstance(node, ast.FunctionDef) and node.name == "add_security_headers":
            return ast.unparse(node)
    raise AssertionError(
        "cannot find add_security_headers function in web_ui_security.py"
    )


class TestLayer1Anchor:
    """Layer 1: ``web_ui_security.py`` 可加载 + 含目标函数。"""

    def test_security_py_loadable(self):
        text = SECURITY_PY.read_text(encoding="utf-8")
        assert "add_security_headers" in text, (
            "add_security_headers function name not found in "
            "web_ui_security.py; major refactor must update this guard"
        )

    def test_function_body_extractable(self):
        body = _get_add_security_headers_body()
        assert "response.headers" in body, (
            "add_security_headers body must contain 'response.headers' assignment"
        )


class TestLayer2SourceLevelLock:
    """Layer 2: 函数体内必须含每个必需 header 的赋值字面量。"""

    def test_every_required_header_set(self, subtests):
        body = _get_add_security_headers_body()
        missing: list[str] = []
        for header, expected_value in REQUIRED_HEADERS.items():
            with subtests.test(header=header):
                if header not in body:
                    missing.append(f"  {header}: not set in add_security_headers")
                elif expected_value and expected_value not in body:
                    missing.append(
                        f"  {header}: expected value substring "
                        f"{expected_value!r} not found"
                    )
        if missing:
            raise AssertionError(
                f"{len(missing)} required header(s) missing or "
                f"weakened in add_security_headers:\n"
                + "\n".join(missing)
                + "\nFix: restore the header / value or explicitly "
                "update REQUIRED_HEADERS with rationale (security "
                "posture changes require explicit review)."
            )


class TestLayer3RuntimeLock:
    """Layer 3: Flask test_client 实际响应必须含所有必需 header。"""

    def test_runtime_response_contains_all_headers(self, subtests):
        from ai_intervention_agent.web_ui import WebFeedbackUI

        ui = WebFeedbackUI(prompt="r376 test", predefined_options=None, task_id="r376")
        client = ui.app.test_client()
        # 走任意一个 endpoint 触发 after_request hook
        resp = client.get("/api/tasks")
        # 不强求 200（可能 IP 白名单），但 after_request 应已运行
        missing: list[str] = []
        for header, expected_value in REQUIRED_HEADERS.items():
            with subtests.test(header=header):
                if header not in resp.headers:
                    missing.append(f"  {header}: not in response")
                elif expected_value and expected_value not in resp.headers[header]:
                    missing.append(
                        f"  {header}: runtime value "
                        f"{resp.headers[header]!r} does not contain "
                        f"expected substring {expected_value!r}"
                    )
        if missing:
            raise AssertionError(
                f"{len(missing)} required header(s) missing "
                f"or weakened in actual Flask response:\n"
                + "\n".join(missing)
                + "\nFix: after_request hook is not adding the header "
                "at runtime. Verify it's registered + actually runs "
                "for the test endpoint."
            )
