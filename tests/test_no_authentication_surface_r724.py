"""The product has one sign-in page, and no other sign-in flow.

The MCP server is local stdio. The Web UI has no login for this computer. A Web UI that
listens beyond this computer asks other devices for the API token on one page,
``sign_in.html``, which the token wall serves with its ``401`` answer. The main page, the
settings page and the toasts never ask for a sign-in: a ``401`` or ``403`` toast says access
was denied and points at the network settings. This file guards FastMCP, templates, and
first-party front-end code.

A masked input is not a sign-in either: the other password field is a third-party Bark
device key (``PASSWORD_FIELD_IDS`` below).
"""

from __future__ import annotations

import ast
import json
import re
from pathlib import Path

import pytest

REPO = Path(__file__).resolve().parent.parent
PACKAGE = REPO / "src" / "ai_intervention_agent"
LOCALES = PACKAGE / "static" / "locales"
WEB_JS = PACKAGE / "static" / "js"
VSCODE = REPO / "packages" / "vscode"

SIGN_IN_WORDS = {
    "en": re.compile(
        r"sign[ -]?in|log[ -]?in|authenticat|credential|password|token", re.I
    ),
    "zh-CN": re.compile("登录|认证|鉴权|令牌|密码"),
    "zh-TW": re.compile("登入|認證|鑑權|權杖|令牌|密碼"),
}
SETTINGS_HINT = {
    "en": "network access settings",
    "zh-CN": "网络访问控制设置",
    "zh-TW": "網路存取控制設定",
}
VENDORED_WEB_JS = {"marked.js", "prism.js", "tex-mml-chtml.js"}
AUTH_HEADER = re.compile(r"""['"]authorization['"]|\bbearer\s""", re.I)
PASSWORD_FIELD = re.compile(r"""type\s*=\s*['"]?password""", re.I)
INPUT_TAG = re.compile(r"<input\b[^>]*>", re.I | re.S)
FIELD_ID = re.compile(r"""\bid\s*=\s*['"]([^'"]+)['"]""", re.I)
# The password fields that a template may have, by template. Every other template has none.
PASSWORD_FIELD_IDS = {
    # A key from a third party that the user pastes into the settings page.
    "web_ui.html": {"bark-device-key"},
    # The page of the token wall: the one place that asks for the API token.
    "sign_in.html": {"token"},
}


def _status_text(locale: str) -> str:
    data = json.loads((LOCALES / f"{locale}.json").read_text(encoding="utf-8"))
    return str(data["status"]["unauthorized"])


def _first_party_front_end_sources() -> list[Path]:
    sources = [
        path
        for path in WEB_JS.glob("*.js")
        if not path.name.endswith(".min.js") and path.name not in VENDORED_WEB_JS
    ]
    sources += [
        path
        for pattern in ("*.js", "*.ts")
        for path in VSCODE.glob(pattern)
        if not path.name.endswith(".min.js")
    ]
    assert len(sources) > 20
    return sources


@pytest.mark.parametrize("locale", sorted(SIGN_IN_WORDS))
class TestAccessDeniedCopy:
    def test_names_both_status_codes(self, locale: str) -> None:
        text = _status_text(locale)
        assert "401" in text
        assert "403" in text

    def test_never_promises_a_sign_in(self, locale: str) -> None:
        text = _status_text(locale)
        assert SIGN_IN_WORDS[locale].search(text) is None, text

    def test_points_at_the_network_access_settings(self, locale: str) -> None:
        assert SETTINGS_HINT[locale] in _status_text(locale)


class TestNoAuthenticationSurface:
    def test_fastmcp_is_built_without_an_auth_provider(self) -> None:
        tree = ast.parse((PACKAGE / "server.py").read_text(encoding="utf-8"))
        constructors = [
            node
            for node in ast.walk(tree)
            if isinstance(node, ast.Call)
            and isinstance(node.func, ast.Name)
            and node.func.id == "FastMCP"
        ]
        assert constructors, "server.py no longer builds a FastMCP instance"
        for call in constructors:
            assert "auth" not in {kw.arg for kw in call.keywords}

    def test_only_the_listed_templates_have_a_password_field(self) -> None:
        templates = sorted((PACKAGE / "templates").glob("*.html"))
        assert templates
        for path in templates:
            allowed = PASSWORD_FIELD_IDS.get(path.name, set())
            for tag in INPUT_TAG.findall(path.read_text(encoding="utf-8")):
                if PASSWORD_FIELD.search(tag) is None:
                    continue
                field_id = FIELD_ID.search(tag)
                assert field_id is not None, (path, tag)
                assert field_id.group(1) in allowed, (path, tag)

    def test_the_sign_in_page_has_its_one_field(self) -> None:
        html = (PACKAGE / "templates" / "sign_in.html").read_text(encoding="utf-8")
        fields = [tag for tag in INPUT_TAG.findall(html) if PASSWORD_FIELD.search(tag)]

        assert len(fields) == 1

    def test_the_main_page_and_the_first_party_scripts_never_use_the_sign_in_route(
        self,
    ) -> None:
        main_page = (PACKAGE / "templates" / "web_ui.html").read_text(encoding="utf-8")
        assert "/api/session" not in main_page
        for path in _first_party_front_end_sources():
            assert "/api/session" not in path.read_text(encoding="utf-8"), path

    def test_first_party_front_end_code_sets_no_authorization_header(self) -> None:
        for path in _first_party_front_end_sources():
            assert AUTH_HEADER.search(path.read_text(encoding="utf-8")) is None, path
