"""``Content-Security-Policy`` 必须包含 10 个必需 directive 及其关键值。

三层检查：源码 ``_CSP_PREFIX``/``_CSP_SUFFIX``、拼出的完整 CSP 字符串、Flask 响应头。
弱化 ``frame-ancestors``、``object-src``、``script-src`` nonce 等须使测试失败。
"""

from __future__ import annotations

import re
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
SECURITY_PY = REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui_security.py"

# CSP 10 个必需 directive + 关键值要求
# - "value" 为字面 substring（必须出现在 directive 后）
# - "must_not" 为禁用 source-expression（出现即视为弱化）
REQUIRED_CSP_DIRECTIVES: dict[str, dict[str, list[str]]] = {
    "default-src": {"value": ["'self'"], "must_not": ["'unsafe-inline'", "*"]},
    "script-src": {
        "value": ["'self'", "'nonce-"],
        "must_not": ["'unsafe-inline'", "'unsafe-eval'"],
    },
    "style-src": {
        # ``'unsafe-inline'`` 当前显式接受（前端 ``<style>`` 大量内嵌）
        "value": ["'self'"],
        "must_not": ["*"],
    },
    "img-src": {"value": ["'self'", "data:", "blob:"], "must_not": []},
    "font-src": {"value": ["'self'", "data:"], "must_not": ["*"]},
    "connect-src": {"value": ["'self'"], "must_not": ["*"]},
    "worker-src": {"value": ["'self'"], "must_not": ["*"]},
    "frame-ancestors": {
        # clickjacking 防御：frame-ancestors must be 'none', 不能放宽到 'self'
        "value": ["'none'"],
        "must_not": ["'self'", "*"],
    },
    "base-uri": {
        # base 标签注入防御：must be 'self' 或 'none'
        "value": ["'self'"],
        "must_not": ["*"],
    },
    "object-src": {
        # Flash/<object> XSS 防御：object-src must be 'none'
        "value": ["'none'"],
        "must_not": ["'self'", "*"],
    },
}


def _build_full_csp() -> str:
    """读 _CSP_PREFIX + _CSP_SUFFIX，拼出完整 CSP 字符串（含示意 nonce）。"""
    text = SECURITY_PY.read_text(encoding="utf-8")
    prefix_match = re.search(r"_CSP_PREFIX\s*:\s*str\s*=\s*\"([^\"]+)\"", text)
    if not prefix_match:
        raise AssertionError(
            "cannot extract _CSP_PREFIX literal from web_ui_security.py"
        )
    suffix_match = re.search(
        r"_CSP_SUFFIX\s*:\s*str\s*=\s*\(([^)]+)\)",
        text,
        re.DOTALL,
    )
    if not suffix_match:
        raise AssertionError(
            "cannot extract _CSP_SUFFIX literal from web_ui_security.py"
        )
    suffix_raw = suffix_match.group(1)
    suffix_parts = re.findall(r"\"([^\"]+)\"", suffix_raw)
    suffix = "".join(suffix_parts)
    return prefix_match.group(1) + "SAMPLENONCE" + suffix


def _split_directives(csp: str) -> dict[str, str]:
    """把 CSP 字符串切成 {directive_name: directive_value} 字典。"""
    out: dict[str, str] = {}
    for part in csp.split(";"):
        part = part.strip()
        if not part:
            continue
        tokens = part.split(None, 1)
        if not tokens:
            continue
        name = tokens[0]
        value = tokens[1] if len(tokens) > 1 else ""
        out[name] = value
    return out


class TestLayer1Anchor:
    """Layer 1: _CSP_PREFIX / _CSP_SUFFIX 常量可加载，完整 CSP 至少 10 directive。"""

    def test_csp_constants_loadable(self):
        full = _build_full_csp()
        assert "default-src" in full, "CSP must contain default-src"
        assert "script-src" in full, "CSP must contain script-src"
        assert "SAMPLENONCE" in full, (
            "nonce placeholder must be in CSP (prefix/suffix concat)"
        )

    def test_at_least_10_directives(self):
        directives = _split_directives(_build_full_csp())
        assert len(directives) >= 10, (
            f"only {len(directives)} CSP directives, "
            f"expected >= 10. Refactor must update "
            f"REQUIRED_CSP_DIRECTIVES."
        )


class TestLayer2SourceLevelLock:
    """Layer 2: 完整 CSP 字符串含每个必需 directive + 关键值，无弱化。"""

    @pytest.fixture(scope="class")
    @classmethod
    def directives(cls) -> dict[str, str]:
        return _split_directives(_build_full_csp())

    def test_every_required_directive_present(self, directives, subtests):
        for name in REQUIRED_CSP_DIRECTIVES:
            with subtests.test(directive=name):
                assert name in directives, (
                    f"required CSP directive '{name}' missing. "
                    f"Restore in _CSP_PREFIX / _CSP_SUFFIX."
                )

    def test_directive_required_values(self, directives, subtests):
        violations: list[str] = []
        for name, spec in REQUIRED_CSP_DIRECTIVES.items():
            if name not in directives:
                continue
            value = directives[name]
            for needed in spec["value"]:
                with subtests.test(directive=name, value=needed):
                    if needed not in value:
                        violations.append(
                            f"  {name}: missing required value '{needed}'"
                            f" (got: '{value}')"
                        )
        if violations:
            raise AssertionError(
                f"{len(violations)} required CSP value(s) "
                f"missing:\n" + "\n".join(violations)
            )

    def test_directive_forbidden_values_absent(self, directives, subtests):
        violations: list[str] = []
        for name, spec in REQUIRED_CSP_DIRECTIVES.items():
            if name not in directives:
                continue
            value = directives[name]
            for forbidden in spec["must_not"]:
                with subtests.test(directive=name, forbidden=forbidden):
                    if forbidden in value:
                        violations.append(
                            f"  {name}: weakened by forbidden value "
                            f"'{forbidden}' (got: '{value}')"
                        )
        if violations:
            raise AssertionError(
                f"{len(violations)} CSP directive(s) weakened "
                f"by forbidden values:\n" + "\n".join(violations)
            )


class TestLayer3RuntimeLock:
    """Layer 3: Flask test_client 响应 CSP header 含同样 10 directive。"""

    @pytest.fixture(scope="class")
    @classmethod
    def runtime_csp(cls) -> str:
        """启动 minimal Flask app，拿到 ``/`` 响应的 CSP header。"""
        from flask import Flask

        from ai_intervention_agent.web_ui_security import SecurityMixin

        class _DummySecurityApp(SecurityMixin):
            def __init__(self):
                self.app = Flask(__name__)
                self.host = "127.0.0.1"
                self.network_security_config = {"access_control_enabled": False}
                self.setup_security_headers()

                @self.app.route("/_r386_probe")
                def _probe():
                    return "ok"

        dummy = _DummySecurityApp()
        client = dummy.app.test_client()
        resp = client.get("/_r386_probe")
        csp = resp.headers.get("Content-Security-Policy", "")
        if not csp:
            raise AssertionError("runtime CSP header empty / not set")
        return csp

    def test_runtime_csp_has_all_directives(self, runtime_csp, subtests):
        directives = _split_directives(runtime_csp)
        for name in REQUIRED_CSP_DIRECTIVES:
            with subtests.test(directive=name):
                assert name in directives, (
                    f"runtime CSP missing directive '{name}' "
                    f"despite source check passing. Possible monkey-"
                    f"patch / runtime override?"
                )

    def test_runtime_csp_directive_values_match(self, runtime_csp, subtests):
        directives = _split_directives(runtime_csp)
        violations: list[str] = []
        for name, spec in REQUIRED_CSP_DIRECTIVES.items():
            if name not in directives:
                continue
            value = directives[name]
            for needed in spec["value"]:
                with subtests.test(directive=name, value=needed):
                    if needed not in value:
                        violations.append(
                            f"  {name}: missing '{needed}' at runtime (got: '{value}')"
                        )
        if violations:
            raise AssertionError(
                f"{len(violations)} runtime CSP value(s) "
                f"missing:\n" + "\n".join(violations)
            )
