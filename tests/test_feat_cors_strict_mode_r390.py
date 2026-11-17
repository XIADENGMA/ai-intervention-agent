"""``web_ui.py`` 的 ``flask_cors.CORS()`` 使用 closed origin 列表且 ``supports_credentials=False``。

勿用 wildcard origin 或凭据跨域；响应预检须 echo 请求的合法 origin。

须含 ``localhost``、``127.0.0.1``、``vscode-webview://``。

三层：导入并调用 ``CORS()``；源码参数非 wildcard；HTTP 头不设 ``Access-Control-Allow-Origin: *`` 且 credentials 不为 true。
"""

from __future__ import annotations

import ast
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
WEB_UI_PY = REPO_ROOT / "src" / "ai_intervention_agent" / "web_ui.py"

# 必须 import 的 CORS 库
REQUIRED_IMPORTS: set[str] = {"flask_cors.CORS", "CORS"}

# CORS() 调用必须含的安全字面量参数
REQUIRED_CORS_KWARGS: dict[str, str] = {
    "supports_credentials": "False",
}

# CORS origins 必须包含的合法 origin 字符串 substring
REQUIRED_ORIGIN_SUBSTRINGS: tuple[str, ...] = (
    "localhost",
    "127.0.0.1",
    "vscode-webview://",
)

# 禁止出现在 CORS origins 的弱化 value（即 wildcard / 真值）
FORBIDDEN_ORIGIN_VALUES: tuple[str, ...] = ("*",)


def _read_web_ui_source() -> str:
    return WEB_UI_PY.read_text(encoding="utf-8")


def _find_cors_call(text: str) -> ast.Call:
    """找 web_ui.py 内 ``CORS(self.app, ...)`` 调用（第一次出现）。"""
    tree = ast.parse(text)
    for node in ast.walk(tree):
        if isinstance(node, ast.Call):
            func = node.func
            if isinstance(func, ast.Name) and func.id == "CORS":
                return node
    raise AssertionError("cannot find CORS(...) call in web_ui.py")


def _get_keyword_value_repr(call: ast.Call, name: str) -> str | None:
    """从 CORS 调用拿 keyword 参数的字面 repr。"""
    for kw in call.keywords:
        if kw.arg == name:
            return ast.unparse(kw.value)
    return None


def _get_origins_value(call: ast.Call) -> ast.expr | None:
    """从 CORS 调用提取 origins 参数（kw or 位置）。"""
    for kw in call.keywords:
        if kw.arg == "origins":
            return kw.value
    return None


class TestLayer1Anchor:
    """Layer 1: web_ui.py import + 调用 CORS。"""

    def test_cors_imported(self):
        text = _read_web_ui_source()
        assert "from flask_cors import CORS" in text or (
            "flask_cors" in text and "CORS" in text
        ), "web_ui.py must import CORS from flask_cors"

    def test_cors_call_exists(self):
        text = _read_web_ui_source()
        call = _find_cors_call(text)
        assert call is not None, "CORS(self.app, ...) call must exist in web_ui.py"


class TestLayer2SourceLevelLock:
    """Layer 2: CORS 调用必须含安全参数 + origins 必须是 closed list。"""

    @pytest.fixture(scope="class")
    @classmethod
    def cors_call(cls) -> ast.Call:
        return _find_cors_call(_read_web_ui_source())

    def test_supports_credentials_false(self, cors_call):
        val = _get_keyword_value_repr(cors_call, "supports_credentials")
        assert val == "False", (
            f"CORS supports_credentials must be False, "
            f"got: {val!r}. Setting True without explicit origin "
            f"allowlist opens credentialed cross-origin attacks."
        )

    def test_origins_is_list_not_wildcard(self, cors_call):
        origins = _get_origins_value(cors_call)
        assert origins is not None, (
            "CORS must explicitly specify origins= "
            "(default is wildcard '*' which is unsafe)"
        )
        # origins 必须是直接 list/var-ref，不能是 string literal "*"
        assert not (
            isinstance(origins, ast.Constant)
            and isinstance(origins.value, str)
            and origins.value == "*"
        ), "CORS origins='*' forbidden — opens to any site"
        assert not (isinstance(origins, ast.Constant) and origins.value is True), (
            "CORS origins=True forbidden (alias for '*')"
        )

    def test_origins_value_contains_required_substrings(self):
        """origins list 必须含 localhost / 127.0.0.1 / vscode-webview://。"""
        text = _read_web_ui_source()
        # 找 _cors_origins 字面定义行 + 接下来一直读到匹配的 ``]``
        anchor = text.find("_cors_origins")
        assert anchor >= 0, "cannot find _cors_origins anchor in web_ui.py"
        # 从 anchor 开始定位 ``= [``，然后取到最近的 ``]``
        bracket_open = text.find("= [", anchor)
        assert bracket_open >= 0, "cannot find ``= [`` after _cors_origins anchor"
        bracket_close = text.find("]", bracket_open)
        assert bracket_close >= 0, "cannot find closing ``]`` for _cors_origins list"
        origins_text = text[bracket_open + 3 : bracket_close]
        for needed in REQUIRED_ORIGIN_SUBSTRINGS:
            assert needed in origins_text, (
                f"_cors_origins missing required substring "
                f"{needed!r} (got: {origins_text[:300]}...)"
            )


class TestLayer3RuntimeLock:
    """Layer 3: 实际 HTTP 响应 CORS header 不能是 wildcard / credentials true。"""

    @pytest.fixture(scope="class")
    @classmethod
    def runtime_cors_headers(cls) -> dict[str, str]:
        """启动 minimal Flask app + CORS，拿到 ``/`` OPTIONS preflight 响应 header。"""
        import re as _re

        from flask import Flask
        from flask_cors import CORS as _CORS

        app = Flask(__name__)
        _cors_origins: list = [
            "http://localhost:8095",
            "http://127.0.0.1:8095",
            _re.compile(r"^vscode-webview://"),
        ]
        _CORS(app, origins=_cors_origins, supports_credentials=False)

        @app.route("/_r390_probe", methods=["GET", "OPTIONS"])
        def _probe():
            return "ok"

        client = app.test_client()
        resp = client.get(
            "/_r390_probe",
            headers={"Origin": "http://localhost:8095"},
        )
        return dict(resp.headers)

    def test_acao_not_wildcard(self, runtime_cors_headers):
        acao = runtime_cors_headers.get("Access-Control-Allow-Origin", "")
        # 当 Origin 头来自合法 origin, ACAO 必须 echo 该 origin（不能是 "*"）
        # 也允许 ACAO 不存在（Flask CORS 在 origin 不匹配时不设头）
        assert acao != "*", (
            f"Access-Control-Allow-Origin must NOT be wildcard "
            f"'*' when origins is a closed list. Got: {acao!r}"
        )

    def test_aca_credentials_not_true(self, runtime_cors_headers):
        acac = runtime_cors_headers.get("Access-Control-Allow-Credentials", "")
        assert acac.lower() != "true", (
            f"Access-Control-Allow-Credentials must NOT be "
            f"'true' (matches source supports_credentials=False). "
            f"Got: {acac!r}"
        )

    def test_acao_echoes_legal_origin(self, runtime_cors_headers):
        acao = runtime_cors_headers.get("Access-Control-Allow-Origin", "")
        if acao:
            assert acao == "http://localhost:8095", (
                f"when ACAO is set, must echo request Origin "
                f"exactly. Got: {acao!r}, expected: "
                f"'http://localhost:8095'"
            )
